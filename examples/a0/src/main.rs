//! Autoradio 0 (a0) — the mobile Autoradio UX for Kobo.
//!
//! Cobalt's chrome is deliberately absent here: a0 is the home application, so
//! the runtime draws no top bar and no forced Back arrow. Navigation is owned
//! by the app and always visible:
//!
//! - The bottom action bar is the one persistent chrome: Simplex (opens the
//!   menu of viewpoints), Ask... (opens the chatbox), and the current voice
//!   mode (Listen / Talk).
//! - Simplex opens a menu of viewpoints: apps and content pages, but also
//!   agents and people. Every viewpoint is a Texture in Exact, named by its
//!   texture ref.
//! - The prompt bar opens the chatbox. A prompt field opens the reader's own
//!   keyboard; submitted words stay in the chatbox with an honest local reply
//!   until the Choir computer route is wired.
//! - Dual voice modes are explicit: Listen is the radio/voice output path;
//!   Talk is the voice-input path that will be served by a tiny local model
//!   (tinier-voca) and the Autoradio desk.
//! - Back is never the runtime's broken top bar: each detail page carries a
//!   large `Back` row, and Simplex is always one tap away.
//!
//! The app is intentionally a thin client: no synthesis, no local LLM, no
//! shared state. It is the shell that the server-side Autoradio programme and
//! speech contract will feed.

use kobo_sdk::keyboard::{TextEntry, Typing};
use kobo_sdk::{action_id, ActionId, Context, Glyph, KoboApp, Screen, ScreenBuilder};
use std::process::ExitCode;

const SIMPLEX: &str = "simplex";
const PROMPT: &str = "prompt";
const VOICE: &str = "voice";
const BACK: &str = "back";
const TYPE_PROMPT: &str = "type-prompt";
const ASK_HERE: &str = "ask-here";
const QUICK_MENU: &str = "quick-menu";
const QUICK_CHAT: &str = "quick-chat";
const VOICE_LISTEN: &str = "voice-listen";
const VOICE_TALK: &str = "voice-talk";
const ADD_MAIL: &str = "add-mail";
const ADD_SHOW: &str = "add-show";
const RECORD: &str = "record";
const DISTRIBUTE: &str = "distribute";
const MENU_NEXT: &str = "menu-next";
const MENU_PREV: &str = "menu-prev";
const MENU_PAGE: usize = 5;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum VoiceMode {
    #[default]
    Listen,
    Talk,
}

impl VoiceMode {
    const fn label(self) -> &'static str {
        match self {
            Self::Listen => "Listen",
            Self::Talk => "Talk",
        }
    }

    const fn next(self) -> Self {
        match self {
            Self::Listen => Self::Talk,
            Self::Talk => Self::Listen,
        }
    }

    const fn line(self) -> &'static str {
        match self {
            Self::Listen => "Listen: the Autoradio desk speaks. Audio will arrive from your Choir computer.",
            Self::Talk => "Talk: your prompt goes to the Autoradio desk. Tinier-voca will bring local voice here.",
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::Listen => 0,
            Self::Talk => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum View {
    #[default]
    Radio,
    Menu,
    Chat,
    /// A viewpoint page, named by its id in [`VIEWPOINTS`].
    Page(&'static str),
}

#[derive(Clone, Copy, Debug)]
struct Viewpoint {
    id: &'static str,
    title: &'static str,
    kind: &'static str,
    glyph: Glyph,
    summary: &'static str,
    texture: &'static str,
    body: &'static [&'static str],
}

const VIEWPOINTS: &[Viewpoint] = &[
    Viewpoint {
        id: "radio",
        title: "Autoradio",
        kind: "App",
        glyph: Glyph::Headphones,
        summary: "The radio, the queue and what is on air.",
        texture: "texture:autoradio/radio",
        body: &[
            "The Autoradio desk speaks first, then moves through stories, clips and viewpoints.",
            "The phone keeps the run sheet; this Kobo client will play the programme and speech generated on your Choir computer.",
            "Use Listen to hear the radio, or Talk to send a prompt to the desk.",
        ],
    },
    Viewpoint {
        id: "paper",
        title: "Autopaper",
        kind: "Content",
        glyph: Glyph::News,
        summary: "Today's paper, composed from fresh Exact Textures.",
        texture: "texture:paper/front",
        body: &[
            "Autopaper is a composed front page, not a fixed feed: stories are fresh Textures ranked by prominence and recency.",
            "On this client every story opens as a viewpoint page, with the same single-bar chrome as the rest of A0.",
            "The live front will load here from Choir once the thin-client programme contract lands.",
        ],
    },
    Viewpoint {
        id: "notebook",
        title: "My notebook",
        kind: "Content",
        glyph: Glyph::Note,
        summary: "Your edition, interests and what the paper has learned.",
        texture: "texture:notebook",
        body: &[
            "The notebook is readable, editable text on your Choir computer, never a hidden profile.",
            "It holds the topics and standing preferences that shape your edition and your Autoradio programme.",
            "You can change or delete any line of it from another signed-in client.",
        ],
    },
    Viewpoint {
        id: "textures",
        title: "Textures",
        kind: "Content",
        glyph: Glyph::Book,
        summary: "Every viewpoint in Exact: pages, apps, agents and people.",
        texture: "texture:textures",
        body: &[
            "Everything in A0 is fundamentally a Texture in Exact: content pages, app surfaces, agent desks and people.",
            "A viewpoint is a Texture reference plus how it is shown here. The same object can be read on the phone, the web or this reader.",
            "New viewpoints arrive by adding their Texture, without rebuilding the shell.",
        ],
    },
    Viewpoint {
        id: "mail",
        title: "Mail appagent",
        kind: "Agent",
        glyph: Glyph::Chat,
        summary: "The email desk. Add the appagent when you connect mail.",
        texture: "texture:agents/mail",
        body: &[
            "Mail is an appagent: a desk that reads, drafts and answers with you rather than a separate mail client bolted on.",
            "Its space is ready here. When connected, threads and drafted replies appear as viewpoints and can be spoken by the radio.",
            "Nothing connects to a mail server from this device; the Choir computer keeps the credentials and the work.",
        ],
    },
    Viewpoint {
        id: "shows",
        title: "Shows",
        kind: "App",
        glyph: Glyph::Headphones,
        summary: "Podcasts, YouTube and more, as viewpoints.",
        texture: "texture:shows",
        body: &[
            "Shows collect the podcasts and video channels you follow, with the same queue and clip behaviour as on mobile.",
            "Add a show here as a viewpoint; its episodes can then be lead-ins for the Autoradio desk.",
            "On this thin client, audio is fetched from the server or located client-side only when attribution requires it.",
        ],
    },
    Viewpoint {
        id: "agents",
        title: "Agents",
        kind: "Agent",
        glyph: Glyph::App,
        summary: "Autoradio DJ, research desk, mail appagent and more.",
        texture: "texture:agents",
        body: &[
            "Agents are desks you can open as viewpoints: the Autoradio DJ, the research desk, the mail appagent and their successors.",
            "An agent sees the Textures you give it and writes back into Exact; this device is only its window and voice.",
            "Two-way and multiway radio prompts enter the Autoradio desk on your Choir computer and can become speeches shared with other agent-users.",
        ],
    },
    Viewpoint {
        id: "people",
        title: "People",
        kind: "Person",
        glyph: Glyph::Person,
        summary: "Listeners, editors and correspondents as viewpoints.",
        texture: "texture:people",
        body: &[
            "People are viewpoints too: you, editors, correspondents and other listeners are Textures in Exact.",
            "Opening a person shows the perspectives and viewpoints they have recorded or published.",
            "A person is never a hidden dossier; the page is what they chose to publish.",
        ],
    },
    Viewpoint {
        id: "record",
        title: "Record a perspective",
        kind: "Action",
        glyph: Glyph::Note,
        summary: "Record and publish your own viewpoint; voice arrives with tinier-voca.",
        texture: "texture:record",
        body: &[
            "This is the place to record a perspective: a short spoken or written viewpoint, kept as a Texture.",
            "A single small model can already run slowly on this device; tinier-voca will make local voice useful and give this hardware a way to earn credits over time.",
            "Until then, use the chatbox or another signed-in client to draft the viewpoint.",
        ],
    },
    Viewpoint {
        id: "distribute",
        title: "Distribute viewpoints",
        kind: "Action",
        glyph: Glyph::Globe,
        summary: "Share generated speeches with other agent-users once learning is solid.",
        texture: "texture:distribute",
        body: &[
            "Distribution turns a perspective into a speech or post for other agent-users and people.",
            "It unlocks only once Autoradio learning is solid; recorded perspectives can be prepared here first.",
            "Published work earns source rewards, while this device earns hardware credits for the local work it contributes.",
        ],
    },
];

fn viewpoint(id: &str) -> Option<&'static Viewpoint> {
    VIEWPOINTS.iter().find(|viewpoint| viewpoint.id == id)
}

#[derive(Debug)]
struct Line {
    role: &'static str,
    text: String,
}

struct A0 {
    view: View,
    previous: View,
    voice: VoiceMode,
    entry: TextEntry,
    lines: Vec<Line>,
    mail_added: bool,
    show_added: bool,
    recorded: bool,
    distribution_prepared: bool,
    menu_page: usize,
}

impl Default for A0 {
    fn default() -> Self {
        Self {
            view: View::Radio,
            previous: View::Radio,
            voice: VoiceMode::Listen,
            entry: TextEntry::new().opened_by(TYPE_PROMPT),
            lines: Vec::new(),
            mail_added: false,
            show_added: false,
            recorded: false,
            distribution_prepared: false,
            menu_page: 0,
        }
    }
}

impl A0 {
    fn show(&self, context: &mut Context) {
        context.set_screen(self.screen_for(context));
    }

    fn screen_for(&self, _context: &Context) -> Screen {
        if self.entry.is_open() {
            return self.prompt_editor();
        }
        match self.view {
            View::Radio => self.radio_screen(),
            View::Menu => self.menu_screen(),
            View::Chat => self.chat_screen(),
            View::Page(id) => self.page_screen(id),
        }
    }

    /// The one persistent bottom bar. It is actions, not destinations, so no
    /// entry is marked as current; the screen content says where the reader is.
    fn with_bar(&self, screen: ScreenBuilder) -> ScreenBuilder {
        let voice = match self.voice {
            VoiceMode::Listen => "Listen",
            VoiceMode::Talk => "Talk",
        };
        screen.action_bar_marked([
            (SIMPLEX, "Simplex", Some(Glyph::App)),
            (PROMPT, "Ask...", Some(Glyph::Chat)),
            (VOICE, voice, Some(Glyph::Headphones)),
        ])
    }

    fn radio_screen(&self) -> Screen {
        let mut screen = self
            .with_bar(ScreenBuilder::new("a0-radio"))
            .heading("Autoradio 0")
            .secondary("A0 · the mobile Autoradio UX, made for Kobo")
            .text("One app, one bottom bar. Everything else is a viewpoint in Exact.")
            .text(self.voice.line())
            .segmented(
                self.voice.index(),
                [(VOICE_LISTEN, "Listen"), (VOICE_TALK, "Talk")],
            )
            .section("On air")
            .text("Your Autoradio desk is ready. Server-side speech, the programme queue and learning stay on your Choir computer.")
            .section("Compounding value")
            .text("This device earns hardware credits as it runs local voice work; published perspectives earn source rewards.")
            .rows([
                (QUICK_MENU, "Viewpoints", "Open the Simplex menu", Glyph::App),
                (QUICK_CHAT, "Chatbox", "Open the prompt bar", Glyph::Chat),
            ]);
        if self.view == View::Radio && self.voice == VoiceMode::Talk {
            screen = screen.text("Talk is selected: use Ask... to open the chatbox, or wait for tinier-voca on-device speech.");
        }
        screen.build()
    }

    fn menu_screen(&self) -> Screen {
        let pages = VIEWPOINTS.len().div_ceil(MENU_PAGE);
        let page = self.menu_page.min(pages.saturating_sub(1));
        let start = page * MENU_PAGE;
        let end = (start + MENU_PAGE).min(VIEWPOINTS.len());
        let rows = VIEWPOINTS[start..end].iter().map(|viewpoint| {
            let action = format!("vp-{}", viewpoint.id);
            (
                action,
                viewpoint.title.to_owned(),
                format!("{} · {}", viewpoint.kind, viewpoint.summary),
                viewpoint.glyph,
            )
        });
        let mut screen = self
            .with_bar(ScreenBuilder::new("a0-viewpoints"))
            .heading("Viewpoints")
            .secondary(format!(
                "Apps, content, agents and people — Textures in Exact. Page {} of {}.",
                page + 1,
                pages
            ))
            .rows(rows);
        if page + 1 < pages {
            screen = screen.button(MENU_NEXT, "More viewpoints");
        }
        if page > 0 {
            screen = screen.button(MENU_PREV, "Previous viewpoints");
        }
        screen.build()
    }

    fn page_screen(&self, id: &str) -> Screen {
        let Some(viewpoint) = viewpoint(id) else {
            return self
                .with_bar(ScreenBuilder::new("a0-missing"))
                .heading("Viewpoint not found")
                .text("This Texture is not on this device yet.")
                .rows([(
                    BACK,
                    "Back",
                    "Return to the previous screen",
                    Glyph::Previous,
                )])
                .build();
        };
        let mut screen = self
            .with_bar(ScreenBuilder::new(format!("a0-vp-{}", viewpoint.id)))
            .heading(viewpoint.title)
            .secondary(format!(
                "{} · {} · Textures in Exact",
                viewpoint.kind, viewpoint.texture
            ))
            .rows([(
                BACK,
                "Back",
                "Return to the previous screen",
                Glyph::Previous,
            )]);
        for paragraph in viewpoint.body {
            screen = screen.text(*paragraph);
        }
        screen = match viewpoint.id {
            "mail" => {
                if self.mail_added {
                    screen
                        .section("Email appagent")
                        .text("Email appagent added. Its mail threads will appear here as viewpoints when the Choir computer is connected.")
                } else {
                    screen
                        .button(ADD_MAIL, "Add email appagent")
                        .text("No mail account is connected from this reader.")
                }
            }
            "shows" => {
                if self.show_added {
                    screen
                        .section("Shows")
                        .text("Show space added. Add a podcast or channel from your Choir computer; episodes will arrive as viewpoints.")
                } else {
                    screen
                        .button(ADD_SHOW, "Add a show")
                        .text("No shows are subscribed on this device yet.")
                }
            }
            "record" => {
                if self.recorded {
                    screen
                        .section("Recording space")
                        .text("A perspective draft is waiting. Tinier-voca will record and publish it as a Texture on this device.")
                } else {
                    screen
                        .button(RECORD, "Record a perspective")
                        .text("Recording is a placeholder in this first build; the spot is reserved for tinier-voca.")
                }
            }
            "distribute" => {
                if self.distribution_prepared {
                    screen
                        .section("Distribution")
                        .text("A distribution draft is prepared. It stays local until Autoradio learning is solid and you approve sharing.")
                } else {
                    screen
                        .button(DISTRIBUTE, "Prepare distribution")
                        .text("Sharing stays off until Autoradio learning is solid.")
                }
            }
            _ => screen.button(ASK_HERE, "Ask about this viewpoint"),
        };
        screen.build()
    }

    fn chat_screen(&self) -> Screen {
        let mut screen = self
            .with_bar(ScreenBuilder::new("a0-chat"))
            .heading("Chatbox")
            .secondary(format!("Prompt bar · voice mode: {}", self.voice.label()))
            .rows([(
                BACK,
                "Back",
                "Return to the previous screen",
                Glyph::Previous,
            )]);
        if self.lines.is_empty() {
            screen = screen
                .text("Nothing said yet. Tap the prompt field below to open the keyboard, or use Ask... from any page.")
                .text("This build keeps the chatbox locally; answers from the Autoradio desk will arrive here when the Choir computer route is connected.");
        } else {
            let start = self.lines.len().saturating_sub(4);
            for line in &self.lines[start..] {
                screen = screen
                    .section(line.role)
                    .text(kobo_sdk::drawable(&line.text).into_owned());
            }
        }
        screen
            .field(TYPE_PROMPT, "", "Ask about this page or tell the radio...")
            .field_label("Prompt")
            .field_hint("Tap to type. On this device the runtime draws the keyboard.")
            .build()
    }

    fn prompt_editor(&self) -> Screen {
        ScreenBuilder::new("a0-prompt")
            .text_entry_with_hint(
                &self.entry,
                "Prompt",
                "Ask the radio or open a viewpoint. Words stay in the chatbox.",
                "Send",
            )
            .build()
    }

    fn open_page(&mut self, view: View) {
        if self.view != view {
            self.previous = self.view;
            self.view = view;
        }
    }

    fn back(&mut self) {
        let previous = self.previous;
        self.view = if previous == self.view {
            match self.view {
                View::Chat | View::Page(_) | View::Menu => View::Radio,
                View::Radio => View::Radio,
            }
        } else {
            previous
        };
        self.previous = View::Radio;
    }

    fn prompt_handle(&mut self, context: &mut Context, action: ActionId) -> bool {
        let Some(typing) = self.entry.handle(action) else {
            return false;
        };
        match typing {
            Typing::Submitted(text) => {
                self.view = View::Chat;
                self.lines.push(Line { role: "You", text });
                let reply = match self.voice {
                    VoiceMode::Talk => {
                        "Queued as a talk prompt. The Autoradio desk on your Choir computer will answer here; local voice arrives with tinier-voca."
                    }
                    VoiceMode::Listen => {
                        "Queued for the Autoradio desk. Live spoken answers arrive when the Choir computer programme route is connected."
                    }
                };
                self.lines.push(Line {
                    role: "Autoradio",
                    text: reply.to_owned(),
                });
                self.show(context);
            }
            Typing::Changed => self.show(context),
            Typing::Cancelled | Typing::Saved | Typing::Refused(_) => {
                self.view = View::Chat;
                self.show(context);
            }
        }
        true
    }
}

impl KoboApp for A0 {
    fn on_start(&mut self, context: &mut Context) {
        self.show(context);
    }

    fn on_action(&mut self, context: &mut Context, action: ActionId) {
        if action == ActionId::BACK {
            if self.entry.is_open() {
                self.entry.close();
            } else {
                self.back();
            }
            self.show(context);
            return;
        }
        if self.entry.is_open() || action == action_id(TYPE_PROMPT) {
            if self.prompt_handle(context, action) {
                return;
            }
        }
        if action == action_id(BACK) {
            self.back();
            self.show(context);
            return;
        }
        if action == action_id(SIMPLEX) || action == action_id(QUICK_MENU) {
            if self.view == View::Menu {
                self.back();
            } else {
                self.menu_page = 0;
                self.open_page(View::Menu);
            }
            self.show(context);
            return;
        }
        if action == action_id(MENU_NEXT) {
            let pages = VIEWPOINTS.len().div_ceil(MENU_PAGE);
            self.menu_page = (self.menu_page + 1).min(pages.saturating_sub(1));
            self.show(context);
            return;
        }
        if action == action_id(MENU_PREV) {
            self.menu_page = self.menu_page.saturating_sub(1);
            self.show(context);
            return;
        }
        if action == action_id(PROMPT) || action == action_id(QUICK_CHAT) {
            if self.view == View::Chat {
                self.entry.open();
            } else {
                self.open_page(View::Chat);
            }
            self.show(context);
            return;
        }
        if action == action_id(ASK_HERE) {
            self.open_page(View::Chat);
            self.show(context);
            return;
        }
        if action == action_id(VOICE) {
            self.voice = self.voice.next();
            self.show(context);
            return;
        }
        if action == action_id(VOICE_LISTEN) {
            self.voice = VoiceMode::Listen;
            self.show(context);
            return;
        }
        if action == action_id(VOICE_TALK) {
            self.voice = VoiceMode::Talk;
            self.show(context);
            return;
        }
        if action == action_id(ADD_MAIL) {
            self.mail_added = true;
            self.show(context);
            return;
        }
        if action == action_id(ADD_SHOW) {
            self.show_added = true;
            self.show(context);
            return;
        }
        if action == action_id(RECORD) {
            self.recorded = true;
            self.show(context);
            return;
        }
        if action == action_id(DISTRIBUTE) {
            self.distribution_prepared = true;
            self.show(context);
            return;
        }
        if let Some(viewpoint) = VIEWPOINTS
            .iter()
            .find(|viewpoint| action == action_id(&format!("vp-{}", viewpoint.id)))
        {
            self.open_page(View::Page(viewpoint.id));
            self.show(context);
        }
    }
}

fn main() -> ExitCode {
    match kobo_sdk::run("autoradio0", A0::default()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("autoradio0: {error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kobo_sdk::CLARA_BW_METRICS;

    fn current(app: &mut A0) -> Screen {
        let mut context = Context::default();
        app.on_start(&mut context);
        context
            .take_commands()
            .into_iter()
            .find_map(|command| match command {
                kobo_sdk::Command::SetScreen(screen) => Some(screen),
                _ => None,
            })
            .expect("a0 sets a screen")
    }

    #[test]
    fn every_screen_fits_a_clara() {
        let mut app = A0::default();
        let radio = current(&mut app);
        assert_eq!(radio.top_bar.is_none(), true, "a0 owns its own navigation");
        assert!(
            radio.validate(&CLARA_BW_METRICS).is_empty(),
            "radio: {:?}",
            radio.validate(&CLARA_BW_METRICS)
        );

        app.view = View::Menu;
        let menu = current(&mut app);
        assert!(
            menu.validate(&CLARA_BW_METRICS).is_empty(),
            "menu: {:?}",
            menu.validate(&CLARA_BW_METRICS)
        );

        for viewpoint in VIEWPOINTS {
            app.view = View::Page(viewpoint.id);
            let page = current(&mut app);
            let issues = page.validate(&CLARA_BW_METRICS);
            assert!(issues.is_empty(), "{}: {issues:?}", viewpoint.id);
        }

        app.view = View::Chat;
        let chat = current(&mut app);
        assert!(
            chat.validate(&CLARA_BW_METRICS).is_empty(),
            "chat: {:?}",
            chat.validate(&CLARA_BW_METRICS)
        );
    }

    #[test]
    fn simplex_opens_the_viewpoint_menu_and_back_returns() {
        let mut app = A0::default();
        let mut context = Context::default();
        app.on_action(&mut context, action_id(SIMPLEX));
        assert_eq!(app.view, View::Menu);
        app.on_action(&mut context, action_id("vp-paper"));
        assert_eq!(app.view, View::Page("paper"));
        app.on_action(&mut context, action_id(BACK));
        assert_eq!(app.view, View::Menu);
        app.on_action(&mut context, action_id(SIMPLEX));
        assert_eq!(app.view, View::Radio);
    }

    #[test]
    fn prompt_bar_opens_the_chatbox_and_the_field_opens_typing() {
        let mut app = A0::default();
        let mut context = Context::default();
        app.on_action(&mut context, action_id(PROMPT));
        assert_eq!(app.view, View::Chat);
        app.on_action(&mut context, action_id(TYPE_PROMPT));
        assert!(
            app.entry.is_open(),
            "the prompt field opens the keyboard screen"
        );
    }

    #[test]
    fn voice_mode_toggles_between_listen_and_talk() {
        let mut app = A0::default();
        let mut context = Context::default();
        assert_eq!(app.voice, VoiceMode::Listen);
        app.on_action(&mut context, action_id(VOICE));
        assert_eq!(app.voice, VoiceMode::Talk);
        app.on_action(&mut context, action_id(VOICE_LISTEN));
        assert_eq!(app.voice, VoiceMode::Listen);
        app.on_action(&mut context, action_id(VOICE_TALK));
        assert_eq!(app.voice, VoiceMode::Talk);
    }

    #[test]
    fn adding_email_and_shows_is_reflected_on_their_viewpoints() {
        let mut app = A0::default();
        let mut context = Context::default();
        app.view = View::Page("mail");
        app.on_action(&mut context, action_id(ADD_MAIL));
        assert!(app.mail_added);
        app.view = View::Page("shows");
        app.on_action(&mut context, action_id(ADD_SHOW));
        assert!(app.show_added);
    }
}
