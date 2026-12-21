//! Choir on a Kobo: Autopaper and the owner's Choir computer over HTTPS.
//!
//! The app is deliberately read-only. Autopaper is public. Everything on the
//! Choir computer is fetched with one computer-bound read-only API key which
//! Cobalt keeps and the app never sees. PDFs and other formats Cobalt's reader
//! cannot open are named plainly instead of pretending to open them.

use kobo_bookview::{BookView, Step};
use kobo_json::Value;
use kobo_read::{Memory, Outcome, Reader};
use kobo_sdk::credentials::{CredentialEvent, CredentialSetup};
use kobo_sdk::{
    action_id, ActionId, BannerLevel, BarAction, Context, Credential, DeviceRequest, DeviceResult,
    Failure, Glyph, KoboApp, Position, RowLead, Screen, ScreenBuilder, Task, TaskError, TaskId,
    TaskOutcome,
};
use std::process::ExitCode;

const BASE: &str = "https://choir.news";
const CREDENTIAL: &str = "choir";
const INBOX: &str = "Kobo Inbox";
const PAPER_PAGE_LIMIT: usize = 100;
const SECTION_FRONT: &str = "section-front";
const SECTIONS: &str = "sections";
const RESPONSE_CEILING: u32 = 4 * 1024 * 1024;
const FILE_CEILING: u32 = 4 * 1024 * 1024;
const DOWNLOAD_CHUNK: u32 = 2 * 1024 * 1024;
const MAX_BOOK_BYTES: usize = 16 * 1024 * 1024;
const RADIO_CEILING: u32 = 32 * 1024;
const RADIO_QUEUE_PAGE: usize = 5;

const REFRESH: &str = "refresh";
const PREVIOUS: &str = "previous";
const NEXT: &str = "next";
const RELATED_LIMIT: usize = 6;
const NEWSPAPER_PREV: &str = "newspaper-prev";
const NEWSPAPER_NEXT: &str = "newspaper-next";
const NEWSPAPER_STORIES: &str = "newspaper-stories";
const NEWSPAPER_RELATED: &str = "newspaper-related";
const NEWSPAPER_RADIO: &str = "newspaper-radio";
const SWIPE_LEFT_ACTION: &str = "kobod.swipe-left";
const SWIPE_RIGHT_ACTION: &str = "kobod.swipe-right";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum View {
    #[default]
    Home,
    Paper,
    Sections,
    Files,
    Inbox,
    Radio,
    Article,
    Related,
    Source,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Location {
    Computer,
    Inbox,
}

impl Location {
    const fn title(self) -> &'static str {
        match self {
            Self::Computer => "Choir computer",
            Self::Inbox => "From Mac",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct StoryMeta {
    updated_at: String,
    section: String,
    sections: Vec<String>,
    source_count: usize,
    words: usize,
}

impl StoryMeta {
    fn compact_timestamp(&self) -> String {
        compact_timestamp(&self.updated_at)
    }

    fn full_timestamp(&self) -> String {
        full_timestamp(&self.updated_at)
    }

    fn section_names(&self, catalogue: &[Section]) -> String {
        let ids: Vec<&str> = if self.sections.is_empty() {
            if self.section.is_empty() {
                Vec::new()
            } else {
                vec![self.section.as_str()]
            }
        } else {
            self.sections.iter().map(String::as_str).collect()
        };
        let mut names: Vec<String> = Vec::new();
        for id in ids {
            let label = catalogue
                .iter()
                .find(|section| section.id == id)
                .map_or(id, |section| section.label.as_str())
                .to_owned();
            if !names.iter().any(|known| known == &label) {
                names.push(label);
            }
        }
        names.join(", ")
    }

    fn summary_line(&self, catalogue: &[Section]) -> String {
        let mut parts: Vec<String> = Vec::new();
        let stamp = self.compact_timestamp();
        if !stamp.is_empty() {
            parts.push(stamp);
        }
        let sections = self.section_names(catalogue);
        if !sections.is_empty() {
            parts.push(sections);
        }
        if self.source_count > 0 {
            parts.push(format!("{} sources", self.source_count));
        }
        if self.words > 0 {
            parts.push(format!("{} words", self.words));
        }
        parts.join(" · ")
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Story {
    title: String,
    summary: String,
    route: String,
    meta: StoryMeta,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Source {
    id: String,
    title: String,
    url: String,
    snapshot: String,
    /// A cited Autopaper story at this source, when the export names one.
    route: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ReadingPoint {
    route: String,
    title: String,
    meta: StoryMeta,
    page: usize,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Section {
    id: String,
    label: String,
}

#[derive(Debug)]
struct FrontPage {
    stories: Vec<Story>,
    sections: Vec<Section>,
    next_cursor: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Entry {
    name: String,
    is_dir: bool,
    size: u64,
    modified: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Related {
    title: String,
    summary: String,
    route: String,
    meta: StoryMeta,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
struct RadioEntry {
    id: String,
    kind: String,
    state: String,
    title: String,
    caption: String,
    est_seconds: u32,
    updated_at: String,
    speech_url: Option<String>,
    source_label: String,
}

impl RadioEntry {
    fn summary_line(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.kind.is_empty() {
            parts.push(self.kind.clone());
        }
        if self.est_seconds > 0 {
            let minutes = self.est_seconds / 60;
            let seconds = self.est_seconds % 60;
            parts.push(if minutes > 0 {
                format!("{minutes}m {seconds:02}s")
            } else {
                format!("{seconds}s")
            });
        }
        let stamp = compact_timestamp(&self.updated_at);
        if !stamp.is_empty() {
            parts.push(stamp);
        }
        if !self.source_label.is_empty() {
            parts.push(self.source_label.clone());
        }
        parts.join(" · ")
    }
}

#[derive(Debug, Default)]
struct RadioProgramme {
    on_air: Option<RadioEntry>,
    queue: Vec<RadioEntry>,
    queue_total: usize,
    speech_available: bool,
    generated_at: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FileKind {
    Text,
    Shortcut,
}

#[derive(Debug)]
enum Awaiting {
    Front {
        section: String,
        append: bool,
    },
    Story {
        route: String,
        title: String,
        meta: StoryMeta,
        restore_page: Option<usize>,
    },
    Related {
        route: String,
    },
    Radio,
    Listing {
        location: Location,
        path: Vec<String>,
    },
    File {
        title: String,
        kind: FileKind,
    },
    TextureDocument {
        title: String,
    },
    TextureRevision {
        title: String,
    },
    PdfConvert {
        title: String,
    },
    PdfRevision {
        title: String,
    },
    Download,
}

#[derive(Debug)]
struct Download {
    location: Location,
    dir_path: Vec<String>,
    name: String,
    title: String,
    total: usize,
    bytes: Vec<u8>,
    requested: u32,
}

struct Choir {
    view: View,
    credential_setup: CredentialSetup,
    task: Option<(TaskId, Awaiting)>,
    trouble: Option<String>,

    paper: Vec<Story>,
    paper_loaded: bool,
    paper_page: usize,
    paper_error: Option<String>,
    sections: Vec<Section>,
    paper_section: String,
    paper_next_cursor: Option<String>,
    paper_loading_more: bool,
    paper_advance_after_load: bool,
    paper_empty_follows: u8,

    location: Location,
    path: Vec<String>,
    entries: Vec<Entry>,
    list_loaded: bool,
    list_page: usize,
    list_error: Option<String>,

    opening: Option<String>,
    reading_title: Option<String>,
    reading_route: Option<String>,
    reading_meta: StoryMeta,
    reading_stack: Vec<ReadingPoint>,
    newspaper_open: bool,
    source_from_article: bool,
    source_return_view: View,
    view_before_radio: View,
    story_sources: Vec<Source>,
    view_before_related: View,
    radio: Option<RadioProgramme>,
    radio_loaded: bool,
    radio_loading: bool,
    radio_page: usize,
    radio_error: Option<String>,
    related: Vec<Related>,
    related_route: Option<String>,
    related_loaded: bool,
    related_page: usize,
    related_error: Option<String>,
    combined_sources_tab: bool,
    sources_page: usize,
    source_index: Option<usize>,
    source_page: usize,
    book: BookView,
    book_open: bool,
    download: Option<Download>,
}

impl Default for Choir {
    fn default() -> Self {
        Self {
            view: View::Home,
            credential_setup: CredentialSetup::new(CREDENTIAL, "Choir")
                .with_computer_command("kobo secret set choir"),
            task: None,
            trouble: None,
            paper: Vec::new(),
            paper_loaded: false,
            paper_page: 0,
            paper_error: None,
            sections: Vec::new(),
            paper_section: String::new(),
            paper_next_cursor: None,
            paper_loading_more: false,
            paper_advance_after_load: false,
            paper_empty_follows: 0,
            location: Location::Computer,
            path: Vec::new(),
            entries: Vec::new(),
            list_loaded: false,
            list_page: 0,
            list_error: None,
            opening: None,
            reading_title: None,
            reading_route: None,
            reading_meta: StoryMeta::default(),
            reading_stack: Vec::new(),
            newspaper_open: false,
            source_from_article: false,
            source_return_view: View::Article,
            view_before_radio: View::Home,
            story_sources: Vec::new(),
            view_before_related: View::Home,
            radio: None,
            radio_loaded: false,
            radio_loading: false,
            radio_page: 0,
            radio_error: None,
            related: Vec::new(),
            related_route: None,
            related_loaded: false,
            related_page: 0,
            related_error: None,
            combined_sources_tab: false,
            sources_page: 0,
            source_index: None,
            source_page: 0,
            book: BookView::new(),
            book_open: false,
            download: None,
        }
    }
}

fn encode_segment(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn encode_query(value: &str) -> String {
    encode_segment(value)
}

fn file_url(location: Location, path: &[String], name: &str) -> String {
    let mut segments: Vec<String> = Vec::new();
    if location == Location::Inbox {
        segments.push(INBOX.to_owned());
    }
    segments.extend(path.iter().cloned());
    segments.push(name.to_owned());
    let encoded: Vec<String> = segments.iter().map(|part| encode_segment(part)).collect();
    format!("{BASE}/api/files/{}", encoded.join("/"))
}

fn listing_url(location: Location, path: &[String]) -> String {
    let mut segments: Vec<String> = Vec::new();
    if location == Location::Inbox {
        segments.push(INBOX.to_owned());
    }
    segments.extend(path.iter().cloned());
    if segments.is_empty() {
        format!("{BASE}/api/files")
    } else {
        let encoded: Vec<String> = segments.iter().map(|part| encode_segment(part)).collect();
        format!("{BASE}/api/files/{}", encoded.join("/"))
    }
}

fn extension(name: &str) -> String {
    name.rsplit_once('.')
        .map_or_else(String::new, |(_, ext)| ext.to_ascii_lowercase())
}

fn is_text_extension(ext: &str) -> bool {
    matches!(
        ext,
        "md" | "markdown" | "txt" | "text" | "html" | "htm" | "xhtml"
    )
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

fn size_label(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1} MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1_024 {
        format!("{:.0} KB", bytes as f64 / 1_024.0)
    } else {
        format!("{bytes} B")
    }
}

fn directory_label(path: &[String]) -> String {
    path.last().map_or_else(String::new, Clone::clone)
}

fn compact_timestamp(iso: &str) -> String {
    let iso = iso.trim();
    if iso.len() >= 16 && iso.as_bytes().get(10) == Some(&b'T') {
        format!("{} {}", &iso[5..10], &iso[11..16])
    } else {
        iso.to_owned()
    }
}

fn full_timestamp(iso: &str) -> String {
    let iso = iso.trim();
    if iso.len() >= 16 && iso.as_bytes().get(10) == Some(&b'T') {
        format!("{} {} UTC", &iso[..10], &iso[11..16])
    } else {
        iso.to_owned()
    }
}

fn json_string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn json_usize(value: Option<&Value>) -> usize {
    value
        .and_then(Value::as_f64)
        .and_then(|number| usize::try_from(number as i64).ok())
        .unwrap_or(0)
}

fn parse_story_meta(row: &Value) -> StoryMeta {
    StoryMeta {
        updated_at: row
            .get("updated_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        section: row
            .get("section")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned(),
        sections: json_string_list(row.get("sections")),
        source_count: json_usize(row.get("source_count")),
        words: json_usize(row.get("words")),
    }
}

fn html_escape(input: &str) -> String {
    input
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn html_unescape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let Some(end) = after.find(';') else {
            out.push_str(after);
            rest = "";
            break;
        };
        let entity = &after[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" | "QUOT" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16)
                    .ok()
                    .and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => {
                entity[1..].parse::<u32>().ok().and_then(char::from_u32)
            }
            _ => None,
        };
        if let Some(character) = decoded {
            out.push(character);
            rest = &after[end + 1..];
        } else {
            out.push('&');
            rest = &after[1..];
        }
    }
    out.push_str(rest);
    out
}

fn strip_html_tags(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find('<') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let Some(end) = after.find('>') else {
            break;
        };
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

fn collapse_whitespace(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn text_of(html: &str) -> String {
    collapse_whitespace(&html_unescape(&strip_html_tags(html)))
}

fn parse_sources(section_html: &str) -> Vec<Source> {
    let mut sources = Vec::new();
    let mut rest = section_html;
    while let Some(pos) = rest.find("<li ") {
        let after = &rest[pos..];
        let Some(tag_end) = after.find('>') else {
            break;
        };
        let tag = &after[..=tag_end];
        let inner_start = tag_end + 1;
        let Some(li_end) = after[inner_start..].find("</li>") else {
            break;
        };
        let inner = &after[inner_start..inner_start + li_end];
        let id = attr(tag, "id")
            .map(|value| value.trim_start_matches("source-").to_owned())
            .unwrap_or_default();
        let title = inner
            .find("<span class=\"source-title\">")
            .and_then(|start| {
                let tail = &inner[start + "<span class=\"source-title\">".len()..];
                tail.find("</span>").map(|end| text_of(&tail[..end]))
            })
            .unwrap_or_default();
        let url = inner
            .find("<a href=\"")
            .and_then(|start| {
                let tail = &inner[start + "<a href=\"".len()..];
                tail.find('"').map(|end| html_unescape(&tail[..end]))
            })
            .unwrap_or_default();
        let snapshot = inner
            .find("<blockquote")
            .and_then(|start| {
                let tail = &inner[start..];
                let open_end = tail.find('>')? + 1;
                let body = &tail[open_end..];
                body.find("</blockquote>").map(|end| text_of(&body[..end]))
            })
            .unwrap_or_default();
        if !title.is_empty() || !snapshot.is_empty() || !url.is_empty() {
            let route = attr(tag, "data-route")
                .and_then(|value| story_route_from_target(&value))
                .or_else(|| story_route_from_target(&url));
            sources.push(Source {
                id,
                title: if title.is_empty() {
                    format!("Source {}", sources.len() + 1)
                } else {
                    title
                },
                url,
                snapshot,
                route,
            });
        }
        rest = &after[inner_start + li_end + "</li>".len()..];
    }
    sources
}

fn parse_story_document(html: &str) -> (String, Vec<Source>) {
    let article = match (html.find("<article"), html.rfind("</article>")) {
        (Some(start), Some(end)) if end > start => &html[start..end + "</article>".len()],
        _ => html,
    };
    let mut body = strip_blocks(article, "<script", "</script>");
    body = strip_blocks(&body, "<style", "</style>");
    let mut sources = Vec::new();
    if let Some(start) = body.find("<section class=\"texture-sources\"") {
        let end = body[start..]
            .find("</section>")
            .map(|offset| start + offset + "</section>".len());
        if let Some(end) = end {
            sources = parse_sources(&body[start..end]);
            let mut without = String::with_capacity(body.len().saturating_sub(end - start));
            without.push_str(&body[..start]);
            without.push_str(&body[end..]);
            body = without;
        }
    }
    apply_source_ref_routes(&body, &mut sources);
    (rewrite_source_refs(&body), sources)
}

fn apply_source_ref_routes(body: &str, sources: &mut [Source]) {
    let mut rest = body;
    while let Some(pos) = rest.find("<a ") {
        let after = &rest[pos..];
        let Some(tag_len) = after.find('>').map(|end| end + 1) else {
            break;
        };
        let tag = &after[..tag_len];
        if tag.contains("texture-source-ref") {
            let id = attr(tag, "data-source-id").or_else(|| {
                attr(tag, "href").and_then(|href| href.strip_prefix("#source-").map(str::to_owned))
            });
            let route = attr(tag, "data-route").and_then(|value| story_route_from_target(&value));
            if let (Some(id), Some(route)) = (id, route) {
                if let Some(source) = sources
                    .iter_mut()
                    .find(|source| source.id == id && source.route.is_none())
                {
                    source.route = Some(route);
                }
            }
        }
        rest = &after[tag_len..];
    }
}

fn story_meta_html(meta: &StoryMeta, catalogue: &[Section]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let stamp = meta.full_timestamp();
    if !stamp.is_empty() {
        parts.push(format!("Updated {}", html_escape(&stamp)));
    }
    let sections = meta.section_names(catalogue);
    if !sections.is_empty() {
        parts.push(html_escape(&sections));
    }
    if meta.source_count > 0 {
        parts.push(format!("{} sources", meta.source_count));
    }
    if meta.words > 0 {
        parts.push(format!("{} words", meta.words));
    }
    if parts.is_empty() {
        return String::new();
    }
    format!("<p><em>{}</em></p>", parts.join(" · "))
}

fn inject_story_meta(html: &str, meta: &StoryMeta, catalogue: &[Section]) -> String {
    let meta_html = story_meta_html(meta, catalogue);
    if meta_html.is_empty() {
        return html.to_owned();
    }
    if let Some(end) = html.find("</h1>") {
        let cut = end + "</h1>".len();
        format!("{}{meta_html}{}", &html[..cut], &html[cut..])
    } else {
        format!("{meta_html}{html}")
    }
}

fn url_host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.trim_start_matches("www.").to_owned()
}

/// The Autopaper story route a link target names, when it stays on Choir.
///
/// A bare `/...` route, or the same path on `choir.news`, is a story; an
/// off-site URL, an API path and a fragment are not.
fn newspaper_bar() -> [(String, String, Glyph); 5] {
    [
        (
            NEWSPAPER_PREV.to_owned(),
            "Prev".to_owned(),
            Glyph::Previous,
        ),
        (
            NEWSPAPER_STORIES.to_owned(),
            "Stories".to_owned(),
            Glyph::News,
        ),
        (
            NEWSPAPER_RELATED.to_owned(),
            "Related".to_owned(),
            Glyph::Globe,
        ),
        (
            NEWSPAPER_RADIO.to_owned(),
            "Radio".to_owned(),
            Glyph::Headphones,
        ),
        (NEWSPAPER_NEXT.to_owned(), "Next".to_owned(), Glyph::Next),
    ]
}

fn story_route_from_target(target: &str) -> Option<String> {
    let target = target.trim();
    if target.is_empty() || target.starts_with('#') {
        return None;
    }
    let path = if let Some(rest) = target
        .strip_prefix("https://choir.news")
        .or_else(|| target.strip_prefix("http://choir.news"))
        .or_else(|| target.strip_prefix("https://www.choir.news"))
        .or_else(|| target.strip_prefix("http://www.choir.news"))
    {
        rest
    } else if target.starts_with('/') && !target.starts_with("//") {
        target
    } else {
        return None;
    };
    let path = path.split(['?', '#']).next().unwrap_or(path);
    if path.is_empty() || path == "/" || !path.starts_with('/') || path.starts_with("/api/") {
        return None;
    }
    Some(path.to_owned())
}

fn parse_front(bytes: &[u8]) -> Option<FrontPage> {
    let text = std::str::from_utf8(bytes).ok()?;
    let root = kobo_json::parse(text).ok()?;
    let rows = root.get("stories")?.as_array()?;
    let stories: Vec<Story> = rows
        .iter()
        .filter_map(|row| {
            let title = row.get("title")?.as_str()?.trim();
            if title.is_empty() {
                return None;
            }
            let route = row
                .get("route")
                .and_then(|route| route.get("permalink").or_else(|| route.get("bare")))
                .and_then(Value::as_str)?
                .to_owned();
            let section = row.get("section").and_then(Value::as_str).unwrap_or("");
            let dek = row.get("dek").and_then(Value::as_str).unwrap_or("");
            let summary = match (section.is_empty(), dek.is_empty()) {
                (true, true) => String::new(),
                (true, false) => dek.to_owned(),
                (false, true) => section.to_owned(),
                (false, false) => format!("{section} · {dek}"),
            };
            Some(Story {
                title: kobo_sdk::drawable(title).into_owned(),
                summary,
                route,
                meta: parse_story_meta(row),
            })
        })
        .collect();
    let sections = root
        .get("sections")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let id = row.get("id")?.as_str()?.trim();
                    let label = row.get("label")?.as_str()?.trim();
                    if id.is_empty() || label.is_empty() {
                        return None;
                    }
                    Some(Section {
                        id: id.to_owned(),
                        label: label.to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let next_cursor = root
        .get("next_cursor")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|cursor| !cursor.is_empty())
        .map(str::to_owned);
    Some(FrontPage {
        stories,
        sections,
        next_cursor,
    })
}

fn parse_radio_entry(row: &Value) -> Option<RadioEntry> {
    let id = row.get("id").and_then(Value::as_str).unwrap_or("").trim();
    let title = row
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if id.is_empty() && title.is_empty() {
        return None;
    }
    let speech_url = row
        .get("speech_url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .map(|url| {
            if url.starts_with('/') {
                format!("{BASE}{url}")
            } else {
                url.to_owned()
            }
        });
    Some(RadioEntry {
        id: id.to_owned(),
        kind: row
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned(),
        state: row
            .get("state")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned(),
        title: if title.is_empty() {
            "Untitled".to_owned()
        } else {
            title.to_owned()
        },
        caption: row
            .get("caption")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned(),
        est_seconds: u32::try_from(json_usize(row.get("est_seconds"))).unwrap_or(u32::MAX),
        updated_at: row
            .get("updated_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned(),
        speech_url,
        source_label: row
            .get("source")
            .and_then(|source| source.get("label"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned(),
    })
}

fn parse_radio_programme(bytes: &[u8]) -> Option<RadioProgramme> {
    let text = std::str::from_utf8(bytes).ok()?;
    let root = kobo_json::parse(text).ok()?;
    let rows = root.get("queue")?.as_array()?;
    let queue: Vec<RadioEntry> = rows.iter().filter_map(parse_radio_entry).collect();
    let on_air = root.get("on_air").and_then(parse_radio_entry);
    let queue_total = json_usize(root.get("queue_total")).max(queue.len());
    let speech_available = root
        .get("speech")
        .and_then(|speech| speech.get("available"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    Some(RadioProgramme {
        on_air,
        queue,
        queue_total,
        speech_available,
        generated_at: root
            .get("generated_at")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned(),
    })
}

fn parse_related(bytes: &[u8]) -> Option<Vec<Related>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let root = kobo_json::parse(text).ok()?;
    let rows = root.get("links")?.as_array()?;
    let links: Vec<Related> = rows
        .iter()
        .filter_map(|row| {
            let title = row.get("title")?.as_str()?.trim();
            if title.is_empty() {
                return None;
            }
            let route = row
                .get("route")
                .and_then(|route| route.get("bare").or_else(|| route.get("permalink")))
                .and_then(Value::as_str)?
                .to_owned();
            let summary = row
                .get("dek")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_owned();
            Some(Related {
                title: kobo_sdk::drawable(title).into_owned(),
                summary,
                route,
                meta: parse_story_meta(row),
            })
        })
        .take(RELATED_LIMIT)
        .collect();
    Some(links)
}

fn strip_blocks(input: &str, open: &str, close: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(pos) = rest.find(open) {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        if let Some(end) = after.find(close) {
            rest = &after[end + close.len()..];
        } else {
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn attr(tag: &str, name: &str) -> Option<String> {
    let needle = format!("{name}=\"");
    let start = tag.find(&needle)? + needle.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_owned())
}

fn sup_label(inner: &str) -> Option<String> {
    let start = inner.find("<sup>")? + "<sup>".len();
    let rest = &inner[start..];
    let end = rest.find("</sup>")?;
    let label = rest[..end].trim();
    (!label.is_empty()).then(|| label.to_owned())
}

fn blank_between(input: &str) -> bool {
    let mut rest = input;
    loop {
        let trimmed = rest.trim_start_matches(char::is_whitespace);
        if let Some(after) = trimmed.strip_prefix("&nbsp;") {
            rest = after;
        } else if let Some(after) = trimmed.strip_prefix("&#160;") {
            rest = after;
        } else {
            return trimmed.is_empty();
        }
    }
}

fn rewrite_source_refs(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    let mut last_marker: Option<String> = None;
    while let Some(pos) = rest.find("<a ") {
        let after = &rest[pos..];
        let Some(tag_len) = after.find('>').map(|end| end + 1) else {
            break;
        };
        let tag = &after[..tag_len];
        let prefix = &rest[..pos];
        if !blank_between(prefix) {
            last_marker = None;
        }
        if tag.contains("texture-source-ref") {
            if let Some(close) = after[tag_len..].find("</a>") {
                let inner = &after[tag_len..tag_len + close];
                let label = sup_label(inner).unwrap_or_else(|| "[source]".to_owned());
                let marker = label.starts_with('[') && label.ends_with(']');
                out.push_str(prefix);
                if marker && last_marker.as_deref() == Some(label.as_str()) {
                    while out.ends_with(char::is_whitespace) {
                        out.pop();
                    }
                } else {
                    let target = attr(tag, "data-source-id")
                        .map(|id| format!("#source-{id}"))
                        .or_else(|| {
                            attr(tag, "href")
                                .map(|href| href.trim().to_owned())
                                .filter(|href| !href.is_empty())
                        })
                        .unwrap_or_else(|| "#source".to_owned());
                    out.push_str(&format!(
                        "<a href=\"{}\">{}</a>",
                        html_escape(&target),
                        html_escape(&label)
                    ));
                    if marker {
                        last_marker = Some(label);
                    } else {
                        last_marker = None;
                    }
                }
                rest = &after[tag_len + close + "</a>".len()..];
                continue;
            }
        }
        let mut opening = tag.to_owned();
        if tag.contains("texture-story-ref") {
            if let Some(route) = attr(tag, "data-route") {
                if let Some(href) = attr(tag, "href") {
                    opening = tag.replacen(
                        &format!("href=\"{href}\""),
                        &format!("href=\"{}\"", html_escape(&route)),
                        1,
                    );
                } else if opening.ends_with('>') {
                    let end = opening.len() - 1;
                    opening.insert_str(end, &format!(" href=\"{}\"", html_escape(&route)));
                }
            }
        }
        last_marker = None;
        out.push_str(&rest[..pos]);
        out.push_str(&opening);
        rest = &after[tag_len..];
    }
    out.push_str(rest);
    out
}

fn source_path(location: Location, path: &[String], name: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    if location == Location::Inbox {
        parts.push(INBOX);
    }
    parts.extend(path.iter().map(String::as_str));
    parts.push(name);
    parts.join("/")
}

fn parse_entries(bytes: &[u8]) -> Option<Vec<Entry>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let root = kobo_json::parse(text).ok()?;
    let rows = root.as_array()?;
    let mut entries: Vec<Entry> = rows
        .iter()
        .filter_map(|row| {
            let name = row.get("name")?.as_str()?.trim();
            if name.is_empty() || is_hidden(name) {
                return None;
            }
            let is_dir = row.get("type").and_then(Value::as_str) == Some("directory");
            let size = row
                .get("size")
                .and_then(Value::as_f64)
                .and_then(|value| u64::try_from(value as i64).ok())
                .unwrap_or(0);
            let modified = row
                .get("modified")
                .and_then(Value::as_str)
                .unwrap_or("")
                .chars()
                .take(10)
                .collect();
            Some(Entry {
                name: kobo_sdk::drawable(name).into_owned(),
                is_dir,
                size,
                modified,
            })
        })
        .collect();
    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Some(entries)
}

fn parse_shortcut_doc_id(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let root = kobo_json::parse(text).ok()?;
    root.get("doc_id")?.as_str().map(str::to_owned)
}

fn parse_current_revision(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let root = kobo_json::parse(text).ok()?;
    root.get("current_revision_id")?.as_str().map(str::to_owned)
}

fn parse_revision_content(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?;
    let root = kobo_json::parse(text).ok()?;
    root.get("content")?.as_str().map(str::to_owned)
}

fn front_url(section: &str, cursor: &str) -> String {
    let mut url = format!("{BASE}/api/platform/publications/front?limit={PAPER_PAGE_LIMIT}");
    if !section.is_empty() {
        url.push_str("&section=");
        url.push_str(&encode_query(section));
    }
    if !cursor.is_empty() {
        url.push_str("&cursor=");
        url.push_str(&encode_query(cursor));
    }
    url
}

impl Choir {
    fn private_fetch(&self, url: String, max_bytes: u32) -> Task {
        Task::Fetch {
            url,
            offset: 0,
            max_bytes,
            credential: Some(Credential::bearer(CREDENTIAL)),
            headers: Vec::new(),
        }
    }

    fn public_fetch(&self, url: String, max_bytes: u32) -> Task {
        Task::Fetch {
            url,
            offset: 0,
            max_bytes,
            credential: None,
            headers: Vec::new(),
        }
    }

    fn private_post(&self, url: String, body: String, max_bytes: u32) -> Task {
        Task::Post {
            url,
            body,
            content_type: "application/json".to_owned(),
            credential: Some(Credential::bearer(CREDENTIAL)),
            headers: Vec::new(),
            max_bytes,
        }
    }

    fn spawn(&mut self, context: &mut Context, work: Task, awaiting: Awaiting) -> bool {
        if self.task.is_some() {
            return false;
        }
        match context.spawn(work) {
            Some(task) => {
                self.task = Some((task, awaiting));
                true
            }
            None => {
                self.trouble = Some("The request could not start. Try again.".to_owned());
                false
            }
        }
    }

    fn start_front(&mut self, context: &mut Context) {
        if self.task.is_some() {
            return;
        }
        self.paper_error = None;
        self.paper_loading_more = false;
        self.paper_advance_after_load = false;
        self.paper_empty_follows = 0;
        let section = self.paper_section.clone();
        let url = front_url(&section, "");
        if !self.spawn(
            context,
            self.public_fetch(url, RESPONSE_CEILING),
            Awaiting::Front {
                section,
                append: false,
            },
        ) {
            self.paper_error = self.trouble.take();
        }
    }

    fn start_front_cursor(
        &mut self,
        context: &mut Context,
        section: String,
        cursor: String,
        append: bool,
        advance: bool,
    ) -> bool {
        if self.task.is_some() {
            return false;
        }
        let url = front_url(&section, &cursor);
        let spawned = self.spawn(
            context,
            self.public_fetch(url, RESPONSE_CEILING),
            Awaiting::Front { section, append },
        );
        if !spawned {
            self.paper_error = self.trouble.take();
        } else if append {
            self.paper_loading_more = true;
            self.paper_advance_after_load = advance;
        }
        spawned
    }

    fn select_section(&mut self, context: &mut Context, section: String) {
        if let Some((task, awaiting)) = &self.task {
            if matches!(awaiting, Awaiting::Front { append: false, .. }) {
                let task = *task;
                context.cancel(task);
                self.task = None;
            } else {
                return;
            }
        }
        self.paper_section = section.clone();
        self.paper.clear();
        self.paper_loaded = false;
        self.paper_page = 0;
        self.paper_error = None;
        self.paper_next_cursor = None;
        self.paper_loading_more = false;
        self.paper_advance_after_load = false;
        self.paper_empty_follows = 0;
        let _ = self.start_front_cursor(context, section, String::new(), false, false);
    }

    fn section_label(&self) -> Option<&str> {
        if self.paper_section.is_empty() {
            return Some("Front page");
        }
        self.sections
            .iter()
            .find(|section| section.id == self.paper_section)
            .map(|section| section.label.as_str())
    }

    fn paper_per_page(&self, context: &Context) -> usize {
        let scale = context.metrics().text_scale.percent().max(100);
        let base = (1800 / scale).max(9) as usize;
        base.saturating_sub(if self.paper_error.is_some() { 2 } else { 0 })
            .max(4)
    }

    fn paper_page_count(&self, context: &Context) -> usize {
        let per_page = self.paper_per_page(context);
        if self.paper.is_empty() {
            0
        } else {
            self.paper.len().div_ceil(per_page)
        }
    }

    fn start_listing(&mut self, context: &mut Context, location: Location, path: Vec<String>) {
        if self.task.is_some() {
            return;
        }
        self.location = location;
        self.path = path.clone();
        self.entries.clear();
        self.list_loaded = false;
        self.list_page = 0;
        self.list_error = None;
        self.trouble = None;
        let url = listing_url(location, &path);
        if !self.spawn(
            context,
            self.private_fetch(url, RESPONSE_CEILING),
            Awaiting::Listing { location, path },
        ) {
            self.list_error = self.trouble.take();
        }
    }

    fn start_radio(&mut self, context: &mut Context) {
        if self.task.is_some() {
            return;
        }
        self.radio_error = None;
        self.radio_loading = true;
        let url = format!("{BASE}/api/autoradio/thin/programme?recent=3");
        if !self.spawn(
            context,
            self.private_fetch(url, RADIO_CEILING),
            Awaiting::Radio,
        ) {
            self.radio_loading = false;
            self.radio_error = self.trouble.take();
        }
    }

    fn open_radio_entry(&mut self, context: &mut Context, entry: RadioEntry) {
        let mut text = String::new();
        text.push_str(&entry.title);
        text.push_str("\n\n");
        let summary = entry.summary_line();
        if !summary.is_empty() {
            text.push_str(&summary);
            text.push_str("\n\n");
        }
        if !entry.state.is_empty() {
            text.push_str(&format!("State: {}\n", entry.state));
        }
        if !entry.id.is_empty() {
            text.push_str(&format!("Entry: {}\n", entry.id));
        }
        if entry.speech_url.is_none() {
            text.push_str("Server speech: not available for this entry\n");
        } else if !self
            .radio
            .as_ref()
            .is_some_and(|programme| programme.speech_available)
        {
            text.push_str("Server speech: not configured on the Choir computer yet\n");
        } else {
            text.push_str("Server speech: available\n");
        }
        if !entry.caption.is_empty() {
            text.push_str("\n");
            text.push_str(&entry.caption);
        }
        self.open_bytes(context, "autoradio.txt", text.as_bytes(), &entry.title);
    }

    fn refresh_current(&mut self, context: &mut Context) {
        match self.view {
            View::Paper => self.start_front(context),
            View::Files | View::Inbox => {
                self.start_listing(context, self.location, self.path.clone());
            }
            View::Radio => self.start_radio(context),
            View::Sections => {
                self.view = View::Paper;
                self.start_front(context);
            }
            View::Home | View::Article | View::Related | View::Source => {}
        }
    }

    fn push_reading_point(&mut self) {
        if !self.newspaper_open {
            return;
        }
        let Some(route) = self.reading_route.clone() else {
            return;
        };
        let Some(title) = self.reading_title.clone() else {
            return;
        };
        let page = self
            .book
            .reader()
            .map(|reader| reader.page_number().saturating_sub(1))
            .unwrap_or(0);
        self.reading_stack.push(ReadingPoint {
            route,
            title,
            meta: self.reading_meta.clone(),
            page,
        });
        if self.reading_stack.len() > 32 {
            self.reading_stack.remove(0);
        }
    }

    fn open_story(&mut self, context: &mut Context, index: usize) {
        let Some(story) = self.paper.get(index).cloned() else {
            return;
        };
        if self.book_open
            && self.newspaper_open
            && self.reading_route.as_deref() == Some(story.route.as_str())
        {
            self.view = View::Article;
            self.trouble = None;
            self.show(context);
            return;
        }
        self.cancel_related_task(context);
        if self.task.is_some() {
            return;
        }
        self.reading_stack.clear();
        self.start_story(context, story.route, story.title, story.meta, None);
        self.show(context);
    }

    fn cancel_related_task(&mut self, context: &mut Context) {
        if matches!(
            self.task.as_ref().map(|(_, awaiting)| awaiting),
            Some(Awaiting::Related { .. })
        ) {
            if let Some((task, _)) = self.task.take() {
                context.cancel(task);
            }
        }
    }

    fn open_linked_story(
        &mut self,
        context: &mut Context,
        route: String,
        title: String,
        meta: StoryMeta,
    ) {
        self.cancel_related_task(context);
        if self.task.is_some() {
            return;
        }
        self.push_reading_point();
        self.source_from_article = false;
        self.source_index = None;
        self.start_story(context, route, title, meta, None);
    }

    fn newspaper_step(&mut self, context: &mut Context, forward: bool) {
        let can_page = if forward {
            self.book.reader().is_some_and(Reader::can_go_forward)
        } else {
            self.book.reader().is_some_and(Reader::can_go_back)
        };
        let reader_action = if forward {
            kobo_read::action::FORWARD
        } else {
            kobo_read::action::BACK
        };
        if can_page {
            let _ = self.book.act(context, action_id(reader_action));
        } else if !self.open_adjacent_story(context, forward) {
            let _ = self.book.act(context, action_id(reader_action));
        }
        self.show(context);
    }

    fn leave_source(&mut self, context: &mut Context) {
        if self.source_from_article {
            self.source_from_article = false;
            self.source_index = None;
            self.view = self.source_return_view;
        } else {
            self.view = View::Related;
            self.combined_sources_tab = true;
            self.source_index = None;
        }
        self.show(context);
    }

    fn handle_swipe(&mut self, context: &mut Context, right: bool) {
        if self.view == View::Source {
            // Both directions return from a source sheet: the natural
            // edge-back is left-to-right (finger moving right), and the
            // opposite direction is accepted while the owner confirms which
            // one they prefer on a source detail page.
            self.leave_source(context);
            return;
        }
        if self.book_open && self.newspaper_open && self.view == View::Article {
            // Natural page turns: finger right-to-left goes forward; finger
            // left-to-right goes back.
            self.newspaper_step(context, !right);
        }
    }

    fn open_adjacent_story(&mut self, context: &mut Context, forward: bool) -> bool {
        self.cancel_related_task(context);
        if self.task.is_some() {
            return false;
        }
        let Some(route) = self.reading_route.clone() else {
            return false;
        };
        let Some(index) = self.paper.iter().position(|story| story.route == route) else {
            return false;
        };
        let next = if forward {
            index.checked_add(1)
        } else {
            index.checked_sub(1)
        };
        let Some(story) = next.and_then(|index| self.paper.get(index).cloned()) else {
            return false;
        };
        self.push_reading_point();
        self.start_story(context, story.route, story.title, story.meta, None);
        true
    }

    fn start_story(
        &mut self,
        context: &mut Context,
        route: String,
        title: String,
        meta: StoryMeta,
        restore_page: Option<usize>,
    ) {
        self.cancel_related_task(context);
        if self.task.is_some() {
            return;
        }
        if self.book_open {
            self.book.close(context);
            self.book_open = false;
            self.newspaper_open = false;
        }
        let url = format!(
            "{BASE}/api/platform/publications/export?route={}&format=html&raw=1",
            encode_query(&route)
        );
        if self.spawn(
            context,
            self.public_fetch(url, RESPONSE_CEILING),
            Awaiting::Story {
                route,
                title: title.clone(),
                meta,
                restore_page,
            },
        ) {
            self.opening = Some(title);
            self.trouble = None;
        }
    }

    fn open_newspaper_link(&mut self, context: &mut Context, target: &str) {
        if let Some(source_id) = target.strip_prefix("#source-") {
            if let Some(index) = self
                .story_sources
                .iter()
                .position(|source| source.id == source_id)
            {
                self.source_from_article = true;
                self.source_return_view = self.view;
                self.view = View::Source;
                self.source_index = Some(index);
                self.source_page = 0;
            }
            return;
        }
        let Some(route) = story_route_from_target(target) else {
            return;
        };
        let (title, meta) = self
            .paper
            .iter()
            .find(|story| story.route == route)
            .map_or_else(
                || (route.clone(), StoryMeta::default()),
                |story| (story.title.clone(), story.meta.clone()),
            );
        self.open_linked_story(context, route, title, meta);
    }

    fn start_related(&mut self, context: &mut Context, route: String) {
        if self.task.is_some() {
            return;
        }
        let url = format!(
            "{BASE}/api/platform/publications/related?route={}&limit={RELATED_LIMIT}",
            encode_query(&route)
        );
        let _ = self.spawn(
            context,
            self.public_fetch(url, RESPONSE_CEILING),
            Awaiting::Related { route },
        );
    }

    fn open_related(&mut self, context: &mut Context) {
        if self.reading_route.is_none() {
            return;
        }
        self.view_before_related = self.view;
        self.view = View::Related;
        self.combined_sources_tab = false;
        self.sources_page = 0;
        self.source_index = None;
        self.source_page = 0;
        if !self.related_loaded {
            if let Some(route) = self.reading_route.clone() {
                if self.task.is_none() {
                    self.start_related(context, route);
                }
            }
        }
        self.show(context);
    }

    fn reset_related(&mut self) {
        self.related.clear();
        self.related_route = None;
        self.related_loaded = false;
        self.related_page = 0;
        self.related_error = None;
        self.combined_sources_tab = false;
        self.sources_page = 0;
        self.source_index = None;
        self.source_page = 0;
    }

    fn start_download(
        &mut self,
        context: &mut Context,
        location: Location,
        dir_path: Vec<String>,
        entry: &Entry,
        title: String,
    ) {
        if self.task.is_some() {
            return;
        }
        if entry.size > MAX_BOOK_BYTES as u64 {
            self.trouble = Some(format!(
                "This book is {}; the app reader opens books up to 16 MB.",
                size_label(entry.size)
            ));
            return;
        }
        let total = usize::try_from(entry.size).unwrap_or(0);
        let requested = DOWNLOAD_CHUNK.min(u32::try_from(total).unwrap_or(u32::MAX));
        let url = file_url(location, &dir_path, &entry.name);
        if self.spawn(
            context,
            Task::Fetch {
                url,
                offset: 0,
                max_bytes: requested.max(1),
                credential: Some(Credential::bearer(CREDENTIAL)),
                headers: Vec::new(),
            },
            Awaiting::Download,
        ) {
            self.opening = Some(title.clone());
            self.trouble = None;
            self.download = Some(Download {
                location,
                dir_path,
                name: entry.name.clone(),
                title,
                total,
                bytes: Vec::new(),
                requested: requested.max(1),
            });
        }
    }

    fn next_download_chunk(&mut self, context: &mut Context) -> bool {
        let Some(download) = self.download.as_ref() else {
            return false;
        };
        if download.bytes.len() >= download.total {
            return false;
        }
        let offset = u32::try_from(download.bytes.len()).unwrap_or(u32::MAX);
        let remaining = download.total.saturating_sub(download.bytes.len());
        let requested = DOWNLOAD_CHUNK
            .min(u32::try_from(remaining).unwrap_or(u32::MAX))
            .max(1);
        let url = file_url(download.location, &download.dir_path, &download.name);
        if self.task.is_some() {
            return false;
        }
        let task = Task::Fetch {
            url,
            offset,
            max_bytes: requested,
            credential: Some(Credential::bearer(CREDENTIAL)),
            headers: Vec::new(),
        };
        let spawned = self.spawn(context, task, Awaiting::Download);
        if spawned {
            if let Some(download) = self.download.as_mut() {
                download.requested = requested;
            }
        }
        spawned
    }

    fn finish_download(&mut self, context: &mut Context) {
        let Some(download) = self.download.take() else {
            self.opening = None;
            return;
        };
        self.open_bytes(context, &download.name, &download.bytes, &download.title);
    }

    fn open_bytes(&mut self, context: &mut Context, name: &str, bytes: &[u8], title: &str) {
        self.open_bytes_mode(context, name, bytes, title, false);
    }

    fn open_newspaper_bytes(
        &mut self,
        context: &mut Context,
        name: &str,
        bytes: &[u8],
        title: &str,
    ) {
        self.open_bytes_mode(context, name, bytes, title, true);
    }

    fn open_bytes_mode(
        &mut self,
        context: &mut Context,
        name: &str,
        bytes: &[u8],
        title: &str,
        newspaper: bool,
    ) {
        if self.book_open {
            self.book.close(context);
            self.book_open = false;
            self.newspaper_open = false;
        }
        let memory = Memory::default();
        match self.book.open_bytes(context, name, bytes, memory) {
            Ok(()) => {
                self.book_open = true;
                self.newspaper_open = newspaper;
                if newspaper {
                    self.book.set_newspaper(context, true);
                }
                self.opening = None;
                self.reading_title = Some(title.to_owned());
                self.reading_route = None;
                self.reading_meta = StoryMeta::default();
                self.source_from_article = false;
                self.story_sources.clear();
                self.reset_related();
                self.trouble = None;
            }
            Err(_) => {
                self.opening = None;
                self.reading_title = None;
                self.newspaper_open = false;
                self.trouble = Some(
                    "This file could not be read as a book or document. PDFs are not supported by Cobalt's reader."
                        .to_owned(),
                );
            }
        }
    }

    fn close_reading(&mut self, context: &mut Context) {
        if let Some((task, _)) = self.task.take() {
            context.cancel(task);
        }
        if self.download.take().is_some() {
            // The download was the task cancelled above.
        }
        self.book.close(context);
        self.book_open = false;
        self.newspaper_open = false;
        self.opening = None;
        self.reading_title = None;
        self.reading_route = None;
        self.reading_meta = StoryMeta::default();
        self.reading_stack.clear();
        self.source_from_article = false;
        self.source_index = None;
        self.story_sources.clear();
        if matches!(self.view, View::Article | View::Related | View::Source) {
            self.view = View::Paper;
        }
        self.reset_related();
        self.show(context);
    }

    fn handle_entry(&mut self, context: &mut Context, index: usize) {
        let Some(entry) = self.entries.get(index).cloned() else {
            return;
        };
        self.trouble = None;
        if entry.is_dir {
            let mut next = self.path.clone();
            next.push(entry.name);
            self.start_listing(context, self.location, next);
            self.show(context);
            return;
        }
        let ext = extension(&entry.name);
        if ext == "pdf" {
            if self.task.is_some() {
                return;
            }
            let source = source_path(self.location, &self.path, &entry.name);
            let body = kobo_json::ObjectBuilder::new()
                .set("source_path", source.as_str())
                .set("title", entry.name.as_str())
                .set("initial_content", "")
                .build()
                .to_json();
            let url = format!("{BASE}/api/texture/files/open");
            if self.spawn(
                context,
                self.private_post(url, body, RESPONSE_CEILING),
                Awaiting::PdfConvert {
                    title: entry.name.clone(),
                },
            ) {
                self.opening = Some(entry.name.clone());
            }
            self.show(context);
            return;
        }
        if ext == "texture" {
            if self.task.is_some() {
                return;
            }
            let url = file_url(self.location, &self.path, &entry.name);
            let title = entry.name.clone();
            if self.spawn(
                context,
                self.private_fetch(url, RESPONSE_CEILING),
                Awaiting::File {
                    title: title.clone(),
                    kind: FileKind::Shortcut,
                },
            ) {
                self.opening = Some(title);
            }
            self.show(context);
            return;
        }
        if ext == "epub" {
            self.start_download(
                context,
                self.location,
                self.path.clone(),
                &entry,
                entry.name.clone(),
            );
            self.show(context);
            return;
        }
        if is_text_extension(&ext) {
            if self.task.is_some() {
                return;
            }
            if entry.size > u64::from(FILE_CEILING) {
                self.trouble = Some(format!(
                    "This document is {}; the app reads documents up to 4 MB.",
                    size_label(entry.size)
                ));
                self.show(context);
                return;
            }
            let url = file_url(self.location, &self.path, &entry.name);
            let title = entry.name.clone();
            if self.spawn(
                context,
                self.private_fetch(url, FILE_CEILING),
                Awaiting::File {
                    title: title.clone(),
                    kind: FileKind::Text,
                },
            ) {
                self.opening = Some(title);
            }
            self.show(context);
            return;
        }
        self.trouble = Some(format!(
            "This file type ({}) is not supported in the app reader yet.",
            if ext.is_empty() { "none" } else { ext.as_str() }
        ));
        self.show(context);
    }

    fn screen(&self, context: &Context) -> Screen {
        if let Some(title) = &self.opening {
            return ScreenBuilder::new("choir-opening")
                .top_bar(kobo_sdk::drawable(title).into_owned())
                .owns_back(true)
                .activity("Fetching from Choir", None)
                .build();
        }
        if self.view == View::Source && self.book_open {
            return self.source_screen(context);
        }
        if self.view == View::Related && self.book_open {
            return self.related_screen(context);
        }
        if self.book_open && (!self.newspaper_open || self.view == View::Article) {
            let title = self.reading_title.as_deref().unwrap_or("Choir");
            if let Some(screen) = self.reading_screen(title) {
                return screen;
            }
        }
        match self.view {
            View::Home => self.home_screen(),
            View::Paper => self.paper_screen(context),
            View::Sections => self.sections_screen(),
            View::Files => self.list_screen(context, Location::Computer),
            View::Inbox => self.list_screen(context, Location::Inbox),
            View::Radio => self.radio_screen(context),
            View::Article => self.paper_screen(context),
            View::Related => self.related_screen(context),
            View::Source => self.source_screen(context),
        }
    }

    fn reading_screen(&self, title: &str) -> Option<Screen> {
        let title = kobo_sdk::drawable(title).into_owned();
        if self.newspaper_open {
            return self
                .book
                .newspaper_screen(&title, &newspaper_bar(), Some(1));
        }
        let mut screen = self.book.screen(&title)?;
        if self.reading_route.is_some() {
            if let Some(bar) = screen.top_bar.as_mut() {
                bar.actions
                    .retain(|action| action.action != action_id("reader-light"));
                bar.actions
                    .push(BarAction::new(action_id("related"), "Related").with_glyph(Glyph::News));
            }
        }
        Some(screen)
    }

    fn related_screen(&self, context: &Context) -> Screen {
        let loading = matches!(
            self.task.as_ref().map(|(_, a)| a),
            Some(Awaiting::Related { .. })
        );
        let sources_tab = self.combined_sources_tab;
        let tabs = [
            ("combined-stories".to_owned(), "Stories".to_owned()),
            (
                "combined-sources".to_owned(),
                format!("Sources ({})", self.story_sources.len()),
            ),
        ];
        let mut prefix = ScreenBuilder::new("choir-related-prefix")
            .tabs(if sources_tab { 1 } else { 0 }, tabs.clone());
        if !sources_tab {
            if let Some(error) = &self.related_error {
                prefix = prefix.banner(
                    if self.related.is_empty() {
                        BannerLevel::Error
                    } else {
                        BannerLevel::Attention
                    },
                    error.clone(),
                );
            }
        }
        let prefix = prefix.build();
        let mut screen = ScreenBuilder::new("choir-related")
            .top_bar("Related & sources")
            .top_bar_action(REFRESH, "Refresh")
            .tabs(if sources_tab { 1 } else { 0 }, tabs);
        if !sources_tab {
            if let Some(error) = &self.related_error {
                screen = screen.banner(
                    if self.related.is_empty() {
                        BannerLevel::Error
                    } else {
                        BannerLevel::Attention
                    },
                    error.clone(),
                );
            }
            let rows: Vec<(String, String)> = self
                .related
                .iter()
                .map(|story| {
                    let meta = story.meta.summary_line(&self.sections);
                    (
                        story.title.clone(),
                        if meta.is_empty() {
                            story.summary.clone()
                        } else {
                            meta
                        },
                    )
                })
                .collect();
            let borrowed: Vec<(&str, &str)> = rows
                .iter()
                .map(|(title, summary)| (title.as_str(), summary.as_str()))
                .collect();
            let pages = context.paginate_rows_under(&borrowed, true, Position::AtTheFoot, &prefix);
            let page = self.related_page.min(pages.len().saturating_sub(1));
            if loading && self.related.is_empty() {
                screen = screen.skeleton(4);
            } else if self.related.is_empty() && !loading {
                screen = screen.empty_state("No related stories for this one.");
            } else if !self.related.is_empty() {
                let shown = pages.get(page).cloned().unwrap_or_default();
                screen = screen.rows(shown.iter().map(|&index| {
                    (
                        format!("related-{index}"),
                        self.related[index].title.clone(),
                        rows[index].1.clone(),
                        RowLead::from(Glyph::News),
                    )
                }));
                if pages.len() > 1 {
                    screen = screen.page_turns(PREVIOUS, NEXT).page_position(
                        u16::try_from(page + 1).unwrap_or(u16::MAX),
                        u16::try_from(pages.len()).unwrap_or(u16::MAX),
                    );
                }
            }
        } else if self.story_sources.is_empty() {
            screen = screen.empty_state("No sources for this story.");
        } else {
            let rows: Vec<(String, String)> = self
                .story_sources
                .iter()
                .map(|source| {
                    let host = url_host(&source.url);
                    (
                        source.title.clone(),
                        if host.is_empty() {
                            "Captured source".to_owned()
                        } else {
                            host
                        },
                    )
                })
                .collect();
            let borrowed: Vec<(&str, &str)> = rows
                .iter()
                .map(|(title, summary)| (title.as_str(), summary.as_str()))
                .collect();
            let pages = context.paginate_rows_under(&borrowed, true, Position::AtTheFoot, &prefix);
            let page = self.sources_page.min(pages.len().saturating_sub(1));
            let shown = pages.get(page).cloned().unwrap_or_default();
            screen = screen.rows(shown.iter().map(|&index| {
                (
                    format!("source-{index}"),
                    self.story_sources[index].title.clone(),
                    rows[index].1.clone(),
                    RowLead::Number(u16::try_from(index + 1).unwrap_or(u16::MAX)),
                )
            }));
            if pages.len() > 1 {
                screen = screen.page_turns(PREVIOUS, NEXT).page_position(
                    u16::try_from(page + 1).unwrap_or(u16::MAX),
                    u16::try_from(pages.len()).unwrap_or(u16::MAX),
                );
            }
        }
        screen
            .bottom_action("back-to-story", "Back to story")
            .build()
    }

    fn source_screen(&self, context: &Context) -> Screen {
        let Some(index) = self.source_index else {
            return ScreenBuilder::new("choir-source")
                .top_bar("Source")
                .empty_state("This source is no longer available.")
                .build();
        };
        let Some(source) = self.story_sources.get(index) else {
            return ScreenBuilder::new("choir-source")
                .top_bar("Source")
                .empty_state("This source is no longer available.")
                .build();
        };
        let mut text = String::new();
        text.push_str(&source.title);
        text.push_str("\n\n");
        if !source.url.is_empty() {
            text.push_str(&source.url);
            text.push_str("\n\n");
        }
        if !source.snapshot.is_empty() {
            text.push_str("Captured excerpt\n\n");
            text.push_str(&source.snapshot);
        }
        let pages = context.paginate(&text, source.route.is_some());
        let page = self.source_page.min(pages.len().saturating_sub(1));
        let mut screen = ScreenBuilder::new("choir-source").top_bar(format!(
            "Source {} of {}",
            index + 1,
            self.story_sources.len()
        ));
        if let Some(paragraphs) = pages.get(page) {
            for paragraph in paragraphs {
                screen = screen.text(paragraph.clone());
            }
        }
        if pages.len() > 1 {
            screen = screen.page_turns(PREVIOUS, NEXT).page_position(
                u16::try_from(page + 1).unwrap_or(u16::MAX),
                u16::try_from(pages.len()).unwrap_or(u16::MAX),
            );
        }
        if source.route.is_some() {
            screen = screen.bottom_action(format!("source-story-{index}"), "Read story");
        }
        screen.build()
    }

    fn radio_screen(&self, context: &Context) -> Screen {
        let mut screen = ScreenBuilder::new("choir-radio")
            .top_bar("Autoradio")
            .top_bar_glyph(REFRESH, "Refresh", Glyph::Refresh);
        if let Some(error) = &self.radio_error {
            screen = screen.banner(
                if self.radio.is_none() {
                    BannerLevel::Error
                } else {
                    BannerLevel::Attention
                },
                error.clone(),
            );
        }
        if self.radio_loading && self.radio.is_none() {
            return screen.skeleton(6).build();
        }
        let Some(programme) = &self.radio else {
            return screen
                .empty_state("No Autoradio programme yet.")
                .bottom_action(REFRESH, "Refresh")
                .build();
        };
        if !programme.generated_at.is_empty() {
            screen = screen.secondary(format!(
                "Programme from {}",
                full_timestamp(&programme.generated_at)
            ));
        }
        screen = screen.section("On air");
        if let Some(entry) = &programme.on_air {
            let summary = entry.summary_line();
            let raw = if summary.is_empty() {
                entry.title.clone()
            } else {
                format!("{} · {}", entry.title, summary)
            };
            let line = kobo_sdk::drawable(&context.clamped_row(&raw, 2, false)).into_owned();
            let end = line.len();
            screen = screen.text_linking(line, [("radio-onair".to_owned(), 0, end)]);
        } else {
            screen = screen.secondary("Nothing on air.");
        }
        let queue_title = if programme.queue_total > programme.queue.len() {
            format!("Up next · {} total", programme.queue_total)
        } else {
            format!("Up next · {}", programme.queue.len())
        };
        screen = screen.section(queue_title);
        if programme.queue.is_empty() {
            screen = screen.secondary("The queue is empty.");
        } else {
            let pages = programme.queue.len().div_ceil(RADIO_QUEUE_PAGE);
            let page = self.radio_page.min(pages.saturating_sub(1));
            let start = page * RADIO_QUEUE_PAGE;
            let end = (start + RADIO_QUEUE_PAGE).min(programme.queue.len());
            let rows: Vec<(String, String, String, RowLead)> = (start..end)
                .map(|index| {
                    let entry = &programme.queue[index];
                    (
                        format!("radio-{index}"),
                        entry.title.clone(),
                        entry.summary_line(),
                        RowLead::from(Glyph::Headphones),
                    )
                })
                .collect();
            screen = screen.rows(rows);
            if pages > 1 {
                screen = screen.page_turns(PREVIOUS, NEXT).page_position(
                    u16::try_from(page + 1).unwrap_or(u16::MAX),
                    u16::try_from(pages).unwrap_or(u16::MAX),
                );
            }
        }
        if !programme.speech_available {
            screen = screen.secondary("Server speech is not configured yet.");
        }
        if self.radio_loading {
            screen = screen.secondary("Refreshing…");
        }
        screen.build()
    }

    fn home_screen(&self) -> Screen {
        let mut screen = ScreenBuilder::new("choir-home")
            .top_bar("Choir")
            .heading("Choir")
            .text("Autopaper and your Choir computer, read over Wi-Fi.");
        if let Some(problem) = &self.trouble {
            screen = screen.banner(BannerLevel::Attention, problem.clone());
        }
        screen
            .buttons([
                ("paper", "Autopaper"),
                ("radio", "Autoradio"),
                ("files", "Choir computer"),
                ("inbox", "From Mac"),
                ("key", "Choir key"),
            ])
            .build()
    }

    fn sections_screen(&self) -> Screen {
        let mut chips: Vec<(String, String, bool)> = Vec::with_capacity(self.sections.len() + 1);
        chips.push((
            SECTION_FRONT.to_owned(),
            "Front page".to_owned(),
            self.paper_section.is_empty(),
        ));
        for section in &self.sections {
            chips.push((
                format!("section-{}", section.id),
                section.label.clone(),
                self.paper_section == section.id,
            ));
        }
        let mut screen = ScreenBuilder::new("choir-sections")
            .top_bar("Autopaper sections")
            .section("Choose a section")
            .chips(chips);
        if self.sections.is_empty() {
            screen = screen.secondary("Open Autopaper once to load the section list.");
        }
        screen.build()
    }

    fn paper_screen(&self, context: &Context) -> Screen {
        let loading = matches!(
            self.task.as_ref().map(|(_, a)| a),
            Some(Awaiting::Front { append: false, .. })
        );
        let footer = self.paper.is_empty() && !loading;
        let per_page = self.paper_per_page(context);
        let pages: Vec<Vec<usize>> = if self.paper.is_empty() {
            Vec::new()
        } else {
            (0..self.paper.len())
                .collect::<Vec<_>>()
                .chunks(per_page)
                .map(|chunk| chunk.to_vec())
                .collect()
        };
        let page = self.paper_page.min(pages.len().saturating_sub(1));
        let title = match self.section_label() {
            Some(label) if !self.paper_section.is_empty() => format!("Autopaper · {label}"),
            _ => "Autopaper".to_owned(),
        };
        let mut screen = ScreenBuilder::new("choir-paper")
            .top_bar(kobo_sdk::drawable(&title).into_owned())
            .top_bar_action(SECTIONS, "Sections")
            .top_bar_glyph(REFRESH, "Refresh", Glyph::Refresh);
        if let Some(error) = &self.paper_error {
            screen = screen.banner(
                if self.paper.is_empty() {
                    BannerLevel::Error
                } else {
                    BannerLevel::Attention
                },
                error.clone(),
            );
        }
        if loading && self.paper.is_empty() {
            screen = screen.skeleton(8);
        } else if self.paper.is_empty() && !loading {
            screen = screen.empty_state("No stories yet.");
        } else if !self.paper.is_empty() {
            let shown = pages.get(page).cloned().unwrap_or_default();
            for &index in &shown {
                let story = &self.paper[index];
                let stamp = story.meta.compact_timestamp();
                let raw = if stamp.is_empty() {
                    format!("{:>2}  {}", index + 1, story.title)
                } else {
                    format!("{:>2}  {}  {}", index + 1, stamp, story.title)
                };
                let line = kobo_sdk::drawable(&context.clamped_row(&raw, 1, false)).into_owned();
                let end = line.len();
                screen = screen.text_linking(line, [(format!("story-{index}"), 0, end)]);
            }
            let has_more = self.paper_next_cursor.is_some();
            if pages.len() > 1 || has_more {
                let of = pages.len() + usize::from(has_more);
                screen = screen.page_turns(PREVIOUS, NEXT).page_position(
                    u16::try_from(page + 1).unwrap_or(u16::MAX),
                    u16::try_from(of).unwrap_or(u16::MAX),
                );
            }
        }
        if footer {
            screen = screen.bottom_action(
                REFRESH,
                if self.paper_error.is_some() {
                    "Try again"
                } else {
                    "Refresh"
                },
            );
        }
        screen.build()
    }

    fn list_screen(&self, context: &Context, listing_view: Location) -> Screen {
        let loading = matches!(
            self.task.as_ref().map(|(_, a)| a),
            Some(Awaiting::Listing { location, .. }) if *location == listing_view
        );
        let title = if self.path.is_empty() {
            listing_view.title().to_owned()
        } else {
            format!("{} · {}", listing_view.title(), directory_label(&self.path))
        };
        let rows: Vec<(String, String)> = self
            .entries
            .iter()
            .map(|entry| {
                let summary = if entry.is_dir {
                    "Folder".to_owned()
                } else {
                    let ext = extension(&entry.name);
                    let kind = if ext == "pdf" {
                        "PDF · converts to text"
                    } else if ext == "epub" {
                        "EPUB"
                    } else if ext == "texture" {
                        "Texture"
                    } else {
                        "File"
                    };
                    let date = if entry.modified.is_empty() {
                        String::new()
                    } else {
                        format!(" · {}", entry.modified)
                    };
                    format!("{} · {}{}", size_label(entry.size), kind, date)
                };
                (entry.name.clone(), summary)
            })
            .collect();
        let borrowed: Vec<(&str, &str)> = rows
            .iter()
            .map(|(name, summary)| (name.as_str(), summary.as_str()))
            .collect();
        let notice = self.list_error.as_deref().or(self.trouble.as_deref());
        let pages = context.paginate_rows_below_notice(&borrowed, true, notice);
        let page = self.list_page.min(pages.len().saturating_sub(1));
        let mut screen = ScreenBuilder::new(match listing_view {
            Location::Computer => "choir-files",
            Location::Inbox => "choir-inbox",
        })
        .top_bar(kobo_sdk::drawable(&title).into_owned());
        if let Some(error) = &self.list_error {
            screen = screen.banner(
                if self.entries.is_empty() {
                    BannerLevel::Error
                } else {
                    BannerLevel::Attention
                },
                error.clone(),
            );
        } else if let Some(note) = &self.trouble {
            screen = screen.banner(BannerLevel::Attention, note.clone());
        }
        if loading && self.entries.is_empty() {
            screen = screen.skeleton(5);
        } else if self.entries.is_empty() && !loading {
            let message = if listing_view == Location::Inbox && self.list_loaded {
                "Nothing from the Mac yet. Run `kobo send <file>` on the Mac, or put a file in `Kobo Inbox/` on your Choir computer."
            } else {
                "This folder is empty."
            };
            screen = screen.empty_state(message);
        } else if !self.entries.is_empty() {
            let shown = pages.get(page).cloned().unwrap_or_default();
            screen = screen.rows(shown.iter().map(|&index| {
                let entry = &self.entries[index];
                let summary = if entry.is_dir {
                    "Folder".to_owned()
                } else {
                    let ext = extension(&entry.name);
                    let kind = if ext == "pdf" {
                        "PDF · converts to text"
                    } else if ext == "epub" {
                        "EPUB"
                    } else if ext == "texture" {
                        "Texture"
                    } else {
                        "File"
                    };
                    format!("{} · {}", size_label(entry.size), kind)
                };
                let lead = if entry.is_dir {
                    RowLead::from(Glyph::Folder)
                } else {
                    RowLead::from(Glyph::Book)
                };
                let action = if entry.is_dir {
                    format!("dir-{index}")
                } else {
                    format!("file-{index}")
                };
                (action, entry.name.clone(), summary, lead)
            }));
            if pages.len() > 1 {
                screen = screen.page_turns(PREVIOUS, NEXT).page_position(
                    u16::try_from(page + 1).unwrap_or(u16::MAX),
                    u16::try_from(pages.len()).unwrap_or(u16::MAX),
                );
            }
        }
        screen.bottom_action(REFRESH, "Refresh").build()
    }

    fn show(&mut self, context: &mut Context) {
        if self.credential_setup.is_open() {
            context.set_screen(self.credential_setup.screen("Choir"));
            return;
        }
        let screen = self.screen(context);
        let article_overlay = matches!(self.view, View::Article | View::Related | View::Source);
        let book_back = self.book_open && (!self.newspaper_open || article_overlay);
        let own_back = self.view != View::Home || book_back || self.opening.is_some();
        context.set_screen(screen.with_own_back(own_back));
    }

    fn private_failure(&mut self, error: TaskError) -> String {
        if matches!(error, TaskError::NoCredential | TaskError::Unauthorized) {
            self.credential_setup = CredentialSetup::new(CREDENTIAL, "Choir")
                .with_computer_command("kobo secret set choir");
            self.credential_setup.open();
        }
        if error == TaskError::NoCredential {
            "No Choir key is on this reader yet. Set one here or run `kobo secret set choir` on the Mac."
                .to_owned()
        } else {
            Failure::of(error).advice.to_owned()
        }
    }

    fn go_back(&mut self, context: &mut Context) {
        if self.credential_setup.is_open() {
            return;
        }
        match self.view {
            View::Home => {}
            View::Paper => {
                self.view = View::Home;
                self.show(context);
            }
            View::Sections => {
                self.view = View::Paper;
                self.show(context);
            }
            View::Files | View::Inbox => {
                if self.path.is_empty() {
                    self.view = View::Home;
                    self.trouble = None;
                    self.show(context);
                } else {
                    self.path.pop();
                    self.start_listing(context, self.location, self.path.clone());
                    self.show(context);
                }
            }
            View::Radio => {
                self.view = self.view_before_radio;
                self.show(context);
            }
            View::Article => {
                self.view = View::Paper;
                self.show(context);
            }
            View::Related => {
                self.view = self.view_before_related;
                self.show(context);
            }
            View::Source => {
                self.view = View::Related;
                self.combined_sources_tab = true;
                self.source_index = None;
                self.show(context);
            }
        }
    }
}

impl KoboApp for Choir {
    fn on_start(&mut self, context: &mut Context) {
        self.credential_setup = CredentialSetup::new(CREDENTIAL, "Choir")
            .with_computer_command("kobo secret set choir");
        self.show(context);
    }

    fn on_resume(&mut self, context: &mut Context) {
        self.credential_setup.recheck(context);
    }

    fn on_foreground(&mut self, context: &mut Context) {
        self.credential_setup.recheck(context);
    }

    fn on_action(&mut self, context: &mut Context, action: ActionId) {
        if self.credential_setup.is_open() {
            if let Some(event) = self.credential_setup.on_action(context, action) {
                if event == CredentialEvent::Saved {
                    self.trouble = None;
                }
                self.show(context);
            }
            return;
        }

        if action == action_id(SWIPE_LEFT_ACTION) {
            self.handle_swipe(context, false);
            return;
        }
        if action == action_id(SWIPE_RIGHT_ACTION) {
            self.handle_swipe(context, true);
            return;
        }

        if self.view == View::Source {
            if action == ActionId::BACK || action == action_id("back-to-source-list") {
                self.leave_source(context);
                return;
            }
            if action == action_id(PREVIOUS) {
                self.source_page = self.source_page.saturating_sub(1);
                self.show(context);
                return;
            }
            if action == action_id(NEXT) {
                self.source_page = self.source_page.saturating_add(1);
                self.show(context);
                return;
            }
            if let Some(index) = self.source_index {
                if action == action_id(&format!("source-story-{index}")) {
                    if let Some(route) = self
                        .story_sources
                        .get(index)
                        .and_then(|source| source.route.clone())
                    {
                        let title = self
                            .story_sources
                            .get(index)
                            .map(|source| source.title.clone())
                            .unwrap_or_else(|| route.clone());
                        let meta = self
                            .paper
                            .iter()
                            .find(|story| story.route == route)
                            .map(|story| story.meta.clone())
                            .unwrap_or_default();
                        self.open_linked_story(context, route, title, meta);
                        self.show(context);
                    }
                    return;
                }
            }
            return;
        }

        if self.view == View::Related {
            if action == ActionId::BACK || action == action_id("back-to-story") {
                self.view = self.view_before_related;
                self.show(context);
                return;
            }
            if action == action_id("combined-stories") {
                self.combined_sources_tab = false;
                self.show(context);
                return;
            }
            if action == action_id("combined-sources") {
                self.combined_sources_tab = true;
                self.show(context);
                return;
            }
            if action == action_id(REFRESH) {
                if let Some(route) = self.reading_route.clone() {
                    self.related_loaded = false;
                    self.related_error = None;
                    self.start_related(context, route);
                }
                self.show(context);
                return;
            }
            if action == action_id(PREVIOUS) {
                if self.combined_sources_tab {
                    self.sources_page = self.sources_page.saturating_sub(1);
                } else {
                    self.related_page = self.related_page.saturating_sub(1);
                }
                self.show(context);
                return;
            }
            if action == action_id(NEXT) {
                if self.combined_sources_tab {
                    self.sources_page = self.sources_page.saturating_add(1);
                } else {
                    self.related_page = self.related_page.saturating_add(1);
                }
                self.show(context);
                return;
            }
            if self.combined_sources_tab {
                for index in 0..self.story_sources.len() {
                    if action == action_id(&format!("source-{index}")) {
                        self.source_index = Some(index);
                        self.source_page = 0;
                        self.source_from_article = false;
                        self.view = View::Source;
                        self.show(context);
                        return;
                    }
                }
                return;
            }
            for index in 0..self.related.len() {
                if action == action_id(&format!("related-{index}")) {
                    let item = self.related[index].clone();
                    self.open_linked_story(context, item.route, item.title, item.meta);
                    self.show(context);
                    return;
                }
            }
            return;
        }

        if self.book_open && (!self.newspaper_open || self.view == View::Article) {
            if self.newspaper_open {
                if let Some(target) = self.book.link_target(action).map(str::to_owned) {
                    self.open_newspaper_link(context, &target);
                    self.show(context);
                    return;
                }
                if action == action_id(NEWSPAPER_PREV) {
                    self.newspaper_step(context, false);
                    return;
                }
                if action == action_id(NEWSPAPER_NEXT) {
                    self.newspaper_step(context, true);
                    return;
                }
                if action == action_id(NEWSPAPER_STORIES) {
                    self.view = View::Paper;
                    self.show(context);
                    return;
                }
                if action == action_id(NEWSPAPER_RELATED) {
                    self.open_related(context);
                    return;
                }
                if action == action_id(NEWSPAPER_RADIO) {
                    self.view_before_radio = self.view;
                    self.view = View::Radio;
                    self.cancel_related_task(context);
                    if !self.radio_loaded {
                        self.start_radio(context);
                    }
                    self.show(context);
                    return;
                }
            }
            if let Some(outcome) = self.book.act(context, action) {
                match outcome {
                    Outcome::Close => {
                        self.close_reading(context);
                        return;
                    }
                    Outcome::Light(level) => {
                        context.device().set_frontlight(level);
                    }
                    _ => {}
                }
                self.show(context);
                return;
            }
            if action == action_id("close-reading") {
                if let Some(outcome) = self.book.act(context, ActionId::BACK) {
                    match outcome {
                        Outcome::Close => {
                            self.close_reading(context);
                            return;
                        }
                        Outcome::Light(level) => {
                            context.device().set_frontlight(level);
                        }
                        _ => {}
                    }
                    self.show(context);
                    return;
                }
                self.close_reading(context);
                return;
            }
            if action == ActionId::BACK {
                if self.newspaper_open {
                    if let Some(point) = self.reading_stack.pop() {
                        self.start_story(
                            context,
                            point.route,
                            point.title,
                            point.meta,
                            Some(point.page),
                        );
                        self.show(context);
                        return;
                    }
                }
                self.close_reading(context);
                return;
            }
            if action == action_id("related") {
                self.open_related(context);
                return;
            }
            self.show(context);
            return;
        }

        if self.opening.is_some() {
            if action == ActionId::BACK {
                self.close_reading(context);
                return;
            }
            return;
        }

        if action == ActionId::BACK {
            self.go_back(context);
            return;
        }

        match action {
            a if a == action_id("paper") => {
                self.view = View::Paper;
                self.trouble = None;
                if !self.paper_loaded || self.paper.is_empty() {
                    self.start_front(context);
                }
                self.show(context);
            }
            a if a == action_id("radio") => {
                self.view_before_radio = self.view;
                self.view = View::Radio;
                self.trouble = None;
                self.cancel_related_task(context);
                if !self.radio_loaded {
                    self.start_radio(context);
                }
                self.show(context);
            }
            a if a == action_id("radio-onair") => {
                if let Some(entry) = self
                    .radio
                    .as_ref()
                    .and_then(|programme| programme.on_air.clone())
                {
                    self.open_radio_entry(context, entry);
                }
                self.show(context);
            }
            a if a == action_id("files") => {
                self.view = View::Files;
                self.start_listing(context, Location::Computer, Vec::new());
                self.show(context);
            }
            a if a == action_id("inbox") => {
                self.view = View::Inbox;
                self.start_listing(context, Location::Inbox, Vec::new());
                self.show(context);
            }
            a if a == action_id("key") => {
                self.trouble = None;
                self.credential_setup.open();
                self.show(context);
            }
            a if a == action_id(REFRESH) => {
                self.refresh_current(context);
                self.show(context);
            }
            a if a == action_id(SECTIONS) => {
                self.view = View::Sections;
                self.show(context);
            }
            a if a == action_id(SECTION_FRONT) => {
                self.view = View::Paper;
                self.select_section(context, String::new());
                self.show(context);
            }
            a if a == action_id(PREVIOUS) => {
                match self.view {
                    View::Paper => self.paper_page = self.paper_page.saturating_sub(1),
                    View::Files | View::Inbox => {
                        self.list_page = self.list_page.saturating_sub(1);
                    }
                    View::Radio => self.radio_page = self.radio_page.saturating_sub(1),
                    View::Home | View::Sections | View::Article | View::Related | View::Source => {}
                }
                self.show(context);
            }
            a if a == action_id(NEXT) => {
                match self.view {
                    View::Paper => {
                        let pages = self.paper_page_count(context);
                        if self.paper_page + 1 < pages {
                            self.paper_page = self.paper_page + 1;
                        } else if let Some(cursor) = self.paper_next_cursor.clone() {
                            let section = self.paper_section.clone();
                            let _ = self.start_front_cursor(context, section, cursor, true, true);
                        }
                    }
                    View::Files | View::Inbox => {
                        self.list_page = self.list_page.saturating_add(1);
                    }
                    View::Radio => self.radio_page = self.radio_page.saturating_add(1),
                    View::Home | View::Sections | View::Article | View::Related | View::Source => {}
                }
                self.show(context);
            }
            a => {
                if let Some(section) = self
                    .sections
                    .iter()
                    .find(|section| a == action_id(&format!("section-{}", section.id)))
                    .map(|section| section.id.clone())
                {
                    self.view = View::Paper;
                    self.select_section(context, section);
                    self.show(context);
                    return;
                }
                for index in 0..self.paper.len() {
                    if a == action_id(&format!("story-{index}")) {
                        self.open_story(context, index);
                        self.show(context);
                        return;
                    }
                }
                for index in 0..self
                    .radio
                    .as_ref()
                    .map_or(0, |programme| programme.queue.len())
                {
                    if a == action_id(&format!("radio-{index}")) {
                        if let Some(entry) = self
                            .radio
                            .as_ref()
                            .and_then(|programme| programme.queue.get(index))
                            .cloned()
                        {
                            self.open_radio_entry(context, entry);
                            self.show(context);
                        }
                        return;
                    }
                }
                for index in 0..self.entries.len() {
                    if a == action_id(&format!("dir-{index}"))
                        || a == action_id(&format!("file-{index}"))
                    {
                        self.handle_entry(context, index);
                        return;
                    }
                }
            }
        }
    }

    fn on_task(&mut self, context: &mut Context, task: TaskId, outcome: TaskOutcome) {
        match self.book.woke(context, task, &outcome) {
            Step::Elsewhere => {}
            Step::Quiet => return,
            Step::Repaint => {
                self.show(context);
                return;
            }
        }
        let Some((waiting, awaiting)) = self.task.take() else {
            return;
        };
        if waiting != task {
            self.task = Some((waiting, awaiting));
            return;
        }
        match awaiting {
            Awaiting::Front { section, append } => match outcome {
                TaskOutcome::Completed(bytes) => {
                    if let Some(page) = parse_front(&bytes) {
                        if !page.sections.is_empty() {
                            self.sections = page.sections;
                        }
                        if self.paper_section == section {
                            if append {
                                self.paper_loading_more = false;
                                let before = self.paper.len();
                                let received = page.stories.len();
                                for story in page.stories {
                                    if !self.paper.iter().any(|known| known.route == story.route) {
                                        self.paper.push(story);
                                    }
                                }
                                self.paper_next_cursor = page.next_cursor.clone();
                                self.paper_loaded = true;
                                if self.paper_advance_after_load {
                                    self.paper_page = self.paper_page.saturating_add(1);
                                    self.paper_advance_after_load = false;
                                }
                                self.paper_error = None;
                                if self.paper.len() == before
                                    && received == 0
                                    && page.next_cursor.is_some()
                                    && self.paper_empty_follows < 4
                                {
                                    self.paper_empty_follows += 1;
                                    let next_section = self.paper_section.clone();
                                    let next_cursor =
                                        self.paper_next_cursor.clone().unwrap_or_default();
                                    let _ = self.start_front_cursor(
                                        context,
                                        next_section,
                                        next_cursor,
                                        true,
                                        true,
                                    );
                                } else {
                                    self.paper_empty_follows = 0;
                                }
                            } else {
                                self.paper = page.stories;
                                self.paper_loaded = true;
                                self.paper_next_cursor = page.next_cursor.clone();
                                self.paper_page = 0;
                                self.paper_loading_more = false;
                                self.paper_advance_after_load = false;
                                self.paper_error = None;
                                if self.paper.is_empty()
                                    && page.next_cursor.is_some()
                                    && self.paper_empty_follows < 4
                                {
                                    self.paper_empty_follows += 1;
                                    let next_section = self.paper_section.clone();
                                    let next_cursor =
                                        self.paper_next_cursor.clone().unwrap_or_default();
                                    let _ = self.start_front_cursor(
                                        context,
                                        next_section,
                                        next_cursor,
                                        false,
                                        false,
                                    );
                                } else {
                                    self.paper_empty_follows = 0;
                                }
                            }
                        }
                    } else {
                        self.paper_loading_more = false;
                        self.paper_advance_after_load = false;
                        if self.paper_section == section {
                            self.paper_error = Some(
                                "Autopaper returned a list that could not be read.".to_owned(),
                            );
                        }
                    }
                }
                TaskOutcome::Failed(error) => {
                    self.paper_loading_more = false;
                    self.paper_advance_after_load = false;
                    if self.paper_section == section {
                        self.paper_error = Some(if append {
                            format!(
                                "More stories could not be loaded: {}",
                                Failure::of(error).advice
                            )
                        } else {
                            format!(
                                "Autopaper could not be loaded: {}",
                                Failure::of(error).advice
                            )
                        });
                    }
                }
                TaskOutcome::Cancelled => {
                    self.paper_loading_more = false;
                    self.paper_advance_after_load = false;
                }
            },
            Awaiting::Story {
                route,
                title,
                meta,
                restore_page,
            } => match outcome {
                TaskOutcome::Completed(bytes) => {
                    let raw = String::from_utf8_lossy(&bytes);
                    let (html, sources) = parse_story_document(&raw);
                    let html = inject_story_meta(&html, &meta, &self.sections);
                    self.open_newspaper_bytes(context, "story.html", html.as_bytes(), &title);
                    if self.book_open {
                        self.story_sources = sources;
                        self.reading_route = Some(route.clone());
                        self.reading_meta = meta;
                        self.view = View::Article;
                        self.source_from_article = false;
                        self.source_index = None;
                        self.related_route = Some(route.clone());
                        if let Some(page) = restore_page {
                            if let Some(reader) = self.book.reader_mut() {
                                reader.set_page(page);
                            }
                        }
                        self.start_related(context, route);
                    }
                }
                TaskOutcome::Failed(error) => {
                    self.opening = None;
                    self.trouble = Some(format!(
                        "The story could not be fetched: {}",
                        Failure::of(error).advice
                    ));
                }
                TaskOutcome::Cancelled => {
                    self.opening = None;
                }
            },
            Awaiting::Radio => {
                self.radio_loading = false;
                match outcome {
                    TaskOutcome::Completed(bytes) => match parse_radio_programme(&bytes) {
                        Some(programme) => {
                            self.radio = Some(programme);
                            self.radio_loaded = true;
                            self.radio_error = None;
                            self.radio_page = 0;
                        }
                        None => {
                            self.radio_loaded = true;
                            self.radio_error =
                                Some("The Autoradio programme could not be read.".to_owned());
                        }
                    },
                    TaskOutcome::Failed(error) => {
                        self.radio_loaded = true;
                        self.radio_error = Some(
                            if matches!(error, TaskError::NoCredential | TaskError::Unauthorized) {
                                self.private_failure(error)
                            } else {
                                format!(
                                    "The Autoradio programme could not be fetched: {}",
                                    Failure::of(error).advice
                                )
                            },
                        );
                    }
                    TaskOutcome::Cancelled => {}
                }
            }
            Awaiting::Related { route } => match outcome {
                TaskOutcome::Completed(bytes) => {
                    if self.related_route.as_deref() == Some(route.as_str()) {
                        if let Some(links) = parse_related(&bytes) {
                            self.related = links;
                            self.related_loaded = true;
                            self.related_error = None;
                            self.related_page = 0;
                        } else {
                            self.related_loaded = true;
                            self.related_error =
                                Some("Related stories could not be read.".to_owned());
                        }
                    }
                }
                TaskOutcome::Failed(error) => {
                    if self.related_route.as_deref() == Some(route.as_str()) {
                        self.related_loaded = true;
                        self.related_error = Some(format!(
                            "Related stories could not be fetched: {}",
                            Failure::of(error).advice
                        ));
                    }
                }
                TaskOutcome::Cancelled => {}
            },
            Awaiting::Listing { location, path } => match outcome {
                TaskOutcome::Completed(bytes) => {
                    if self.location == location && self.path == path {
                        if let Some(entries) = parse_entries(&bytes) {
                            self.entries = entries;
                            self.list_loaded = true;
                            self.list_error = None;
                            self.list_page = 0;
                        } else {
                            self.list_error =
                                Some("The folder listing could not be read.".to_owned());
                        }
                    }
                }
                TaskOutcome::Failed(error) => {
                    if self.location == location && self.path == path {
                        if location == Location::Inbox
                            && path.is_empty()
                            && error == TaskError::NotFound
                        {
                            self.entries.clear();
                            self.list_loaded = true;
                            self.list_error = None;
                        } else if matches!(error, TaskError::NoCredential | TaskError::Unauthorized)
                        {
                            let message = self.private_failure(error);
                            self.list_error = Some(message);
                        } else {
                            self.list_error = Some(format!(
                                "The folder could not be listed: {}",
                                Failure::of(error).advice
                            ));
                        }
                    }
                }
                TaskOutcome::Cancelled => {}
            },
            Awaiting::File { title, kind } => match outcome {
                TaskOutcome::Completed(bytes) => match kind {
                    FileKind::Text => self.open_bytes(context, &title, &bytes, &title),
                    FileKind::Shortcut => match parse_shortcut_doc_id(&bytes) {
                        Some(doc_id) => {
                            let url =
                                format!("{BASE}/api/texture/documents/{}", encode_segment(&doc_id));
                            let _ = self.spawn(
                                context,
                                self.private_fetch(url, RESPONSE_CEILING),
                                Awaiting::TextureDocument { title },
                            );
                        }
                        None => {
                            self.opening = None;
                            self.trouble =
                                Some("This .texture shortcut could not be read.".to_owned());
                        }
                    },
                },
                TaskOutcome::Failed(error) => {
                    self.opening = None;
                    self.trouble = Some(
                        if matches!(error, TaskError::NoCredential | TaskError::Unauthorized) {
                            self.private_failure(error)
                        } else {
                            format!(
                                "The file could not be fetched: {}",
                                Failure::of(error).advice
                            )
                        },
                    );
                }
                TaskOutcome::Cancelled => {
                    self.opening = None;
                }
            },
            Awaiting::TextureDocument { title } => match outcome {
                TaskOutcome::Completed(bytes) => match parse_current_revision(&bytes) {
                    Some(revision_id) => {
                        let url = format!(
                            "{BASE}/api/texture/revisions/{}",
                            encode_segment(&revision_id)
                        );
                        let _ = self.spawn(
                            context,
                            self.private_fetch(url, RESPONSE_CEILING),
                            Awaiting::TextureRevision { title },
                        );
                    }
                    None => {
                        self.opening = None;
                        self.trouble = Some("The Texture document could not be read.".to_owned());
                    }
                },
                TaskOutcome::Failed(error) => {
                    self.opening = None;
                    self.trouble = Some(
                        if matches!(error, TaskError::NoCredential | TaskError::Unauthorized) {
                            self.private_failure(error)
                        } else {
                            format!(
                                "The Texture document could not be fetched: {}",
                                Failure::of(error).advice
                            )
                        },
                    );
                }
                TaskOutcome::Cancelled => {
                    self.opening = None;
                }
            },
            Awaiting::TextureRevision { title } => match outcome {
                TaskOutcome::Completed(bytes) => match parse_revision_content(&bytes) {
                    Some(content) => {
                        self.open_bytes(context, "texture.md", content.as_bytes(), &title)
                    }
                    None => {
                        self.opening = None;
                        self.trouble = Some("The Texture revision could not be read.".to_owned());
                    }
                },
                TaskOutcome::Failed(error) => {
                    self.opening = None;
                    self.trouble = Some(
                        if matches!(error, TaskError::NoCredential | TaskError::Unauthorized) {
                            self.private_failure(error)
                        } else {
                            format!(
                                "The Texture revision could not be fetched: {}",
                                Failure::of(error).advice
                            )
                        },
                    );
                }
                TaskOutcome::Cancelled => {
                    self.opening = None;
                }
            },
            Awaiting::PdfConvert { title } => match outcome {
                TaskOutcome::Completed(bytes) => match parse_current_revision(&bytes) {
                    Some(revision_id) => {
                        let url = format!(
                            "{BASE}/api/texture/revisions/{}",
                            encode_segment(&revision_id)
                        );
                        let spawned = self.spawn(
                            context,
                            self.private_fetch(url, RESPONSE_CEILING),
                            Awaiting::PdfRevision { title },
                        );
                        if !spawned {
                            self.opening = None;
                        }
                    }
                    None => {
                        self.opening = None;
                        self.trouble = Some("The PDF could not be converted.".to_owned());
                    }
                },
                TaskOutcome::Failed(error) => {
                    self.opening = None;
                    self.trouble = Some(
                        if matches!(error, TaskError::NoCredential | TaskError::Unauthorized) {
                            self.private_failure(error)
                        } else {
                            format!(
                                "The PDF could not be converted: {}",
                                Failure::of(error).advice
                            )
                        },
                    );
                }
                TaskOutcome::Cancelled => {
                    self.opening = None;
                }
            },
            Awaiting::PdfRevision { title } => match outcome {
                TaskOutcome::Completed(bytes) => match parse_revision_content(&bytes) {
                    Some(content) if !content.trim().is_empty() => {
                        self.open_bytes(context, "document.md", content.as_bytes(), &title);
                    }
                    Some(_) => {
                        self.opening = None;
                        self.trouble = Some(
                            "This PDF has no extractable text (it may be scanned images)."
                                .to_owned(),
                        );
                    }
                    None => {
                        self.opening = None;
                        self.trouble = Some("The converted PDF text could not be read.".to_owned());
                    }
                },
                TaskOutcome::Failed(error) => {
                    self.opening = None;
                    self.trouble = Some(
                        if matches!(error, TaskError::NoCredential | TaskError::Unauthorized) {
                            self.private_failure(error)
                        } else {
                            format!(
                                "The converted PDF text could not be fetched: {}",
                                Failure::of(error).advice
                            )
                        },
                    );
                }
                TaskOutcome::Cancelled => {
                    self.opening = None;
                }
            },
            Awaiting::Download => match outcome {
                TaskOutcome::Completed(bytes) => {
                    let Some(download) = self.download.as_mut() else {
                        self.opening = None;
                        self.show(context);
                        return;
                    };
                    let received = bytes.len();
                    download.bytes.extend_from_slice(&bytes);
                    let done = received == 0
                        || u32::try_from(received).unwrap_or(u32::MAX) < download.requested
                        || download.bytes.len() >= download.total
                        || download.bytes.len() >= MAX_BOOK_BYTES;
                    if done {
                        self.finish_download(context);
                    } else if !self.next_download_chunk(context) {
                        self.download = None;
                        self.opening = None;
                        self.trouble =
                            Some("The book download stopped before it finished.".to_owned());
                    }
                }
                TaskOutcome::Failed(error) => {
                    self.download = None;
                    self.opening = None;
                    self.trouble = Some(
                        if matches!(error, TaskError::NoCredential | TaskError::Unauthorized) {
                            self.private_failure(error)
                        } else {
                            format!(
                                "The book could not be downloaded: {}",
                                Failure::of(error).advice
                            )
                        },
                    );
                }
                TaskOutcome::Cancelled => {
                    self.download = None;
                    self.opening = None;
                }
            },
        }
        self.show(context);
    }

    fn on_device_result(
        &mut self,
        context: &mut Context,
        request: DeviceRequest,
        result: DeviceResult,
    ) {
        if let Some(event) = self.credential_setup.on_device_result(&request, &result) {
            if event == CredentialEvent::Saved {
                self.trouble = None;
                match self.view {
                    View::Files | View::Inbox => {
                        self.start_listing(context, self.location, self.path.clone());
                    }
                    View::Paper if !self.paper_loaded => self.start_front(context),
                    View::Radio if !self.radio_loaded => self.start_radio(context),
                    View::Home
                    | View::Paper
                    | View::Sections
                    | View::Radio
                    | View::Article
                    | View::Related
                    | View::Source => {}
                }
            }
            self.show(context);
            return;
        }
        if let kobo_sdk::DeviceResult::Frontlight { percent } = result {
            if self.book.took_light(percent) {
                self.show(context);
            }
        }
    }
}

fn main() -> ExitCode {
    match kobo_sdk::run("choir", Choir::default()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("choir: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kobo_sdk::prelude::*;
    use kobo_sdk::CLARA_BW_METRICS;

    #[test]
    fn the_home_screen_fits_a_clara() {
        let mut app = Choir::default();
        let mut context = Context::default();
        app.on_start(&mut context);
        let screen = context
            .take_commands()
            .into_iter()
            .find_map(|command| match command {
                Command::SetScreen(screen) => Some(screen),
                _ => None,
            })
            .expect("on_start sets a screen");
        assert!(screen.validate(&CLARA_BW_METRICS).is_empty());
    }

    #[test]
    fn front_json_parses_stories_sections_and_cursor() {
        let raw = br#"{"stories":[{"title":"A headline","dek":"A summary","section":"world","route":{"bare":"/pub/texture/a","permalink":"/pub/texture/a/v2"}}],"sections":[{"id":"world","label":"World"},{"id":"us","label":"U.S."}],"next_cursor":"next-page"}"#;
        let page = parse_front(raw).expect("front page");
        assert_eq!(page.stories.len(), 1);
        assert_eq!(page.stories[0].title, "A headline");
        assert!(page.stories[0].summary.contains("world"));
        assert_eq!(page.stories[0].route, "/pub/texture/a/v2");
        assert_eq!(page.sections.len(), 2);
        assert_eq!(page.sections[0].id, "world");
        assert_eq!(page.sections[1].label, "U.S.");
        assert_eq!(page.next_cursor.as_deref(), Some("next-page"));
    }

    #[test]
    fn story_export_separates_sources_and_keeps_citation_markers() {
        let raw = r##"<html><body><article><h1>A headline</h1><p>First line <a class="texture-source-ref" href="#source-src_1" data-source-id="src_1">A title<sup>[1]</sup></a>.</p><section class="texture-sources"><h2>Sources</h2><ol><li id="source-src_1"><span class="source-title">A &amp; B title</span> <a href="https://example.com/a?x=1&amp;y=2">https://example.com/a?x=1&amp;y=2</a><blockquote>Captured &quot;quote&quot; here.</blockquote></li></ol></section></article></body></html>"##;
        let (html, sources) = parse_story_document(raw);
        assert!(!html.contains("texture-sources"));
        assert!(html.contains("First line <a href=\"#source-src_1\">[1]</a>."));
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].title, "A & B title");
        assert_eq!(sources[0].url, "https://example.com/a?x=1&y=2");
        assert_eq!(sources[0].snapshot, "Captured \"quote\" here.");
        assert_eq!(url_host(&sources[0].url), "example.com");
        assert!(sources[0].route.is_none());
    }

    #[test]
    fn adjacent_identical_citation_links_collapse() {
        let raw = r##"<html><body><article><p>December 17 <a class="texture-source-ref" href="#source-src_1" data-source-id="src_1"><sup>[1]</sup></a> <a class="texture-source-ref" href="#source-src_1" data-source-id="src_1"><sup>[1]</sup></a>.</p><p>Record of the Year <a class="texture-source-ref" href="#source-src_3" data-source-id="src_3"><sup>[3]</sup></a> <a class="texture-source-ref" href="#source-src_3" data-source-id="src_3"><sup>[3]</sup></a> and <a class="texture-source-ref" href="#source-src_3" data-source-id="src_3"><sup>[3]</sup></a> <a class="texture-source-ref" href="#source-src_4" data-source-id="src_4"><sup>[4]</sup></a>.</p></article></body></html>"##;
        let (html, _) = parse_story_document(raw);
        assert!(html.contains("December 17 <a href=\"#source-src_1\">[1]</a>."));
        assert!(!html.contains("#source-src_1\">[1]</a> <a"));
        assert!(html.contains(
            "Record of the Year <a href=\"#source-src_3\">[3]</a> and <a href=\"#source-src_3\">[3]</a> <a href=\"#source-src_4\">[4]</a>."
        ));
    }

    #[test]
    fn story_and_source_refs_keep_their_routes_from_export_attributes() {
        let raw = r##"<html><body><article><p>See <a class="texture-source-ref" href="#source-src_9" data-source-id="src_9" data-kind="story" data-route="/pub/texture/cited"><sup>[1]</sup></a> and <a class="texture-story-ref" data-kind="story" data-route="/pub/texture/linked">the other story</a>.</p><section class="texture-sources"><ol><li id="source-src_9" data-kind="story" data-route="/pub/texture/cited"><span class="source-title">Cited story</span><a href="https://choir.news/pub/texture/cited">https://choir.news/pub/texture/cited</a></li></ol></section></article></body></html>"##;
        let (html, sources) = parse_story_document(raw);
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].route.as_deref(), Some("/pub/texture/cited"));
        assert!(html.contains("<a href=\"#source-src_9\">[1]</a>"));
        assert!(html.contains(
            "<a class=\"texture-story-ref\" data-kind=\"story\" data-route=\"/pub/texture/linked\" href=\"/pub/texture/linked\">"
        ));
        assert_eq!(
            story_route_from_target("https://choir.news/pub/texture/linked?ref=1#top").as_deref(),
            Some("/pub/texture/linked")
        );
        assert!(story_route_from_target("https://example.com/pub/texture/linked").is_none());
        assert!(story_route_from_target("#source-src_9").is_none());
    }

    #[test]
    fn thin_radio_programme_parses_on_air_queue_and_speech_state() {
        let raw = br#"{"version":41,"sheet_epoch":0,"generated_at":"2026-12-20T05:00:00Z","on_air":{"id":"d-s1","kind":"story","state":"on_air","title":"On air story","caption":"Caption one","est_seconds":42.9,"updated_at":"2026-12-20T04:30:00Z","speech_url":"/api/autoradio/thin/speech/d-s1","source":{"ref":"pub:x@v1","label":"Autopaper"}},"queue":[{"id":"d-s2","kind":"clip","state":"ahead","title":"Clip two","caption":"Caption two","est_seconds":90,"speech_url":"/api/autoradio/thin/speech/d-s2"},{"id":"d-s3","kind":"story","state":"ahead","title":"Story three","caption":"","est_seconds":120}],"queue_total":40,"speech":{"available":true,"format":"wav"}}"#;
        let programme = parse_radio_programme(raw).expect("programme");
        assert_eq!(programme.queue_total, 40);
        assert!(programme.speech_available);
        let on_air = programme.on_air.expect("on air");
        assert_eq!(on_air.title, "On air story");
        assert_eq!(on_air.est_seconds, 42);
        assert_eq!(on_air.source_label, "Autopaper");
        assert_eq!(
            on_air.speech_url.as_deref(),
            Some("https://choir.news/api/autoradio/thin/speech/d-s1")
        );
        assert_eq!(programme.queue.len(), 2);
        assert_eq!(programme.queue[1].title, "Story three");
        assert!(programme.queue[1].speech_url.is_none());
    }

    #[test]
    fn newspaper_bar_names_the_five_persistent_controls() {
        let bar = newspaper_bar();
        let labels: Vec<(&str, &str)> = bar
            .iter()
            .map(|(action, label, _)| (action.as_str(), label.as_str()))
            .collect();
        assert_eq!(
            labels,
            [
                (NEWSPAPER_PREV, "Prev"),
                (NEWSPAPER_STORIES, "Stories"),
                (NEWSPAPER_RELATED, "Related"),
                (NEWSPAPER_RADIO, "Radio"),
                (NEWSPAPER_NEXT, "Next"),
            ]
        );
    }

    #[test]
    fn inline_citation_opens_the_source_sheet_and_back_returns_to_the_article() {
        let mut app = Choir::default();
        let mut context = Context::default();
        app.view = View::Article;
        app.book_open = true;
        app.newspaper_open = true;
        app.reading_route = Some("/pub/texture/story".into());
        app.reading_title = Some("A story".into());
        app.story_sources = vec![Source {
            id: "src_1".into(),
            title: "A source".into(),
            url: "https://example.com/a".into(),
            snapshot: "A captured excerpt.".into(),
            route: Some("/pub/texture/cited".into()),
        }];
        app.open_newspaper_link(&mut context, "#source-src_1");
        assert_eq!(app.view, View::Source);
        assert!(app.source_from_article);
        assert_eq!(app.source_index, Some(0));
        assert_eq!(app.source_return_view, View::Article);
        app.on_action(&mut context, ActionId::BACK);
        assert_eq!(app.view, View::Article);
        assert!(!app.source_from_article);
        assert!(app.source_index.is_none());
    }

    #[test]
    fn a_story_opens_as_a_newspaper_page_with_its_bar_and_inline_links() {
        let mut app = Choir::default();
        let mut context = Context::default();
        let raw = r##"<html><body><article><h1>A headline</h1><p>Read <a class="texture-story-ref" data-kind="story" data-route="/pub/texture/next">the next story</a> and the note <a class="texture-source-ref" href="#source-src_1" data-source-id="src_1"><sup>[1]</sup></a>.</p><section class="texture-sources"><ol><li id="source-src_1" data-kind="story" data-route="/pub/texture/cited"><span class="source-title">Cited story</span></li></ol></section></article></body></html>"##;
        let (html, sources) = parse_story_document(raw);
        let html = inject_story_meta(&html, &StoryMeta::default(), &[]);
        app.open_newspaper_bytes(&mut context, "story.html", html.as_bytes(), "A headline");
        assert!(app.book_open);
        assert!(app.newspaper_open);
        app.story_sources = sources;
        app.reading_route = Some("/pub/texture/story".into());
        app.reading_title = Some("A headline".into());
        app.view = View::Article;
        let screen = app.reading_screen("A headline").expect("newspaper screen");
        assert!(screen.page_turns.is_none());
        let nav = screen.nav_bar.as_ref().expect("persistent bar");
        assert_eq!(nav.destinations.len(), 5);
        assert_eq!(nav.selected, Some(1));
        assert!(screen.validate(&CLARA_BW_METRICS).is_empty());
    }

    #[test]
    fn source_sheet_horizontal_swipes_return_to_the_article() {
        for swipe in [SWIPE_LEFT_ACTION, SWIPE_RIGHT_ACTION] {
            let mut app = Choir::default();
            let mut context = Context::default();
            app.view = View::Source;
            app.book_open = true;
            app.newspaper_open = true;
            app.reading_route = Some("/pub/texture/story".into());
            app.reading_title = Some("A story".into());
            app.source_from_article = true;
            app.source_return_view = View::Article;
            app.source_index = Some(0);
            app.on_action(&mut context, action_id(swipe));
            assert_eq!(
                app.view,
                View::Article,
                "{swipe} should return to the article"
            );
            assert!(!app.source_from_article);
            assert!(app.source_index.is_none());
        }
    }

    #[test]
    fn article_horizontal_swipes_turn_pages() {
        let mut app = Choir::default();
        let mut context = Context::default();
        let paragraph = "A long paragraph for paging across the newspaper page. ".repeat(28);
        let raw = format!(
            "<html><body><article><h1>Long story</h1><p>{paragraph}</p><p>{paragraph}</p><p>{paragraph}</p></article></body></html>"
        );
        let (html, sources) = parse_story_document(&raw);
        app.open_newspaper_bytes(&mut context, "story.html", html.as_bytes(), "Long story");
        app.story_sources = sources;
        app.reading_route = Some("/pub/texture/long".into());
        app.reading_title = Some("Long story".into());
        app.view = View::Article;
        let pages = app.book.reader().expect("reader").page_count();
        assert!(pages > 1, "the test story needs more than one page");
        assert_eq!(app.book.reader().expect("reader").page_number(), 1);
        app.on_action(&mut context, action_id(SWIPE_LEFT_ACTION));
        assert_eq!(app.book.reader().expect("reader").page_number(), 2);
        app.on_action(&mut context, action_id(SWIPE_RIGHT_ACTION));
        assert_eq!(app.book.reader().expect("reader").page_number(), 1);
    }

    #[test]
    fn story_metadata_inserts_after_the_heading() {
        let html = "<article><h1>Title</h1><p>Body.</p></article>";
        let meta = StoryMeta {
            updated_at: "2026-12-20T05:30:00Z".into(),
            section: "world".into(),
            sections: vec!["world".into()],
            source_count: 5,
            words: 260,
        };
        let sections = vec![Section {
            id: "world".into(),
            label: "World".into(),
        }];
        let out = inject_story_meta(html, &meta, &sections);
        assert!(out.contains("Updated 2026-12-20 05:30 UTC · World · 5 sources · 260 words"));
        assert!(out.find("</h1>").unwrap() < out.find("Updated").unwrap());
    }

    #[test]
    fn file_listing_is_sorted_with_directories_first() {
        let raw = br#"[{"name":"b.pdf","type":"file","size":10,"modified":"2026-12-20T00:00:00Z"},{"name":"sub","type":"directory","size":0,"modified":"2026-12-19T00:00:00Z"},{"name":".hidden","type":"file","size":1,"modified":""}]"#;
        let entries = parse_entries(raw).expect("entries");
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].name, "sub");
        assert_eq!(entries[1].name, "b.pdf");
    }
}
