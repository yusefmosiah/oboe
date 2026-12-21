# Handoff — Autoradio 0 (a0), Choir on Kobo, and Autoradio freshness

Date: 2026-12-20
Repo: `yusefmosiah/oboe` (`~/Dev/oboe`) — the thin Kobo/Autopaper/Autoradio experiment, cloned from Cobalt fork branch `a0-autoradio0` at `e998b4587`. The code actually running on N365 is `kobod` + `kobo-choir` (`examples/choir`), launched by `start.sh`.
Scope: the Cobalt/Kobo thin-client spike, the replacement of the Cobalt launcher with our own single Autoradio app (a0), the iPhone Autoradio old-story fix, and the Texture code/data identity direction.

This handoff is the narrative companion to the compact goal file:
`go-choir: docs/definitions/choir-kobo-thin-client-and-autoradio-2026-12-20.md` (K17).

## Current state

- **Kobo N365 (192.168.1.168, firmware 4.45.23655) is reachable over SSH** with `~/.ssh/kobo_cobalt`. It runs the stock Kobo reader when Cobalt/a0 is not open.
- **Autoradio 0 (a0) is deployed as the device home app.** `/mnt/onboard/.adds/cobalt/start.sh` launches `kobo-a0` instead of `kobo-launcher`; the NickelMenu entry was renamed to **Autoradio 0**. The old launch script is kept at `/mnt/onboard/.adds/cobalt/start-cobalt.sh` as an immediate rollback to the old Cobalt launcher.
- **a0 is the first shell, not the finished radio.** It renders from the Cobalt SDK/kobod panel runtime (no Cobalt launcher, no Cobalt shell chrome, no runtime Back arrow) and has local placeholder viewpoints/chat replies. It is not yet wired to the Choir computer programme/speech endpoint or to tinier-voca.
- **The iPhone old-story defect is fixed in a local go-choir commit but is not yet reviewed, landed or deployed.** The fix changes ranking, candidate age payload and desk prompt freshness rules.

## What a0 does now

Source: `examples/a0/src/main.rs` (branch `a0-autoradio0`).

- One persistent bottom action bar on every screen:
  - **Simplex** — opens/closes the Viewpoints menu.
  - **Ask...** — opens the Chatbox; a prompt field opens the Kobo keyboard.
  - **Listen / Talk** — toggles the two voice modes.
- **Viewpoints** are all shown with a `texture:` reference and kind:
  - Apps/content: Autoradio, Autopaper, My notebook, Textures.
  - Agents: Mail appagent, Agents.
  - App/agent/content: Shows.
  - People: People.
  - Actions: Record a perspective, Distribute viewpoints.
- Viewpoints are two pages of five rows (the panel cannot fit all ten without clipping).
- Every detail/chat page carries its own large **Back** row. a0 never asks for `owns_back` and is launched as the home app, so the broken runtime top-bar/back is absent.
- Reserved spaces/state exist for adding an email appagent, adding a show, recording a perspective and preparing distribution. They are honest local placeholders, not network operations.
- No local TTS/AI model is linked. No microphone or audio playback is wired yet.

## Cobalt repository state

Repository: `/Users/wiz/Dev/Cobalt`

Branches:
- `main` at `21f886352` (upstream/fork base; untouched).
- `choir-handoff-2026-12-20` at `7b4bba79b` — clean Choir app handoff:
  - `examples/choir` thin Choir app (moved from `apps/choir` to the package convention).
  - Autopaper sections/pagination, story metadata, combined Related & sources tabs, source detail pagination.
  - `kobo-read`/`kobo-ui` fixes: removed the top-bar inset regression that caused the enlarged Back target to overlap page links and broke two tests; preserved stock reader.
  - Choir credential allowlist and shelf listing/category.
- `a0-autoradio0` at `b0c8595e4` — stacked on `choir-handoff-2026-12-20`:
  - adds `examples/a0` (`kobo-a0`, manifest id `a0`, display name Autoradio 0).
  - adds `kobo-a0` to `INSTALLED_PACKAGES` and changes `START_SCRIPT` in `crates/kobo-cli/src/main.rs` to launch `kobo-a0`.
  - adds `a0: "Reading"` to `tools/generate-app-pages.mjs` and regenerates `crates/kobo-cli/src/ui/store-listing.json`.
- Nothing has been pushed to a remote.

Device binaries currently deployed:

| Binary | SHA-256 |
|---|---|
| `/mnt/onboard/.adds/cobalt/bin/kobo-a0` | `95a676bb8e5d8d4b54e6b55de64db794f7a6b00a7a7da453a34c999c750f2d36` |
| `/mnt/onboard/.adds/cobalt/bin/kobod` | `6b09da7a0f53b975b290fc28ba49df77bc96bf419e1ab09efd62146e6d7871b8` |
| `/mnt/onboard/.adds/cobalt/bin/kobo-choir` | `502d054a1cdc1d2335b43bb75a9f52269e127ef614c05bd297f7aa018c491af1` (newspaper V1 + S3 thin Autoradio view; `kobo-choir.prev` is `d2e3bc7f...`) |
| `/mnt/onboard/.adds/cobalt/bin/kobod` | `d04971b44e5d4c58e70eeb4f6dd3bc1d950d2c73d84e06799cfa30877b78e3d1` (`device-write`; allowlists `/api/autoradio/thin/programme`, `/queue`, `/speech/<id>`; `kobod.prev` is `6b09da7a...`) |

`kobod` must be built with `--features device-write`; the earlier rebuild without it removed `--present` and prevented Cobalt/a0 from opening the panel. The local `target/armv7-unknown-linux-musleabihf/release/kobod` now has the feature.

Tests run and passing:
- Cobalt/Oboe: `kobo-a0` 5, `kobo-choir` 11, `kobo-read` 192 + 1 article + 3 foot, `kobo-bookview` 50, `kobo-policy` 236, `kobo-cli` 1171 (1 ignored), `kobo-ui` 523, `kobo-protocol` 182, `kobod` 298; `kobo-sdk` pass.
- `cargo fmt --all -- --check` passes.
- The Kobo device was not tested interactively after the final launch-script change; open the **Autoradio 0** menu entry on the device to verify.

## go-choir repository state

Repository: `/Users/wiz/Dev/go-choir`
Branch: `fix/autoradio-freshness-2026-12-20` at `4ed888f31` (local, not pushed; based on `origin/main` `0599e3a77` plus unrelated legal commit `df7572b49`).

Commits:
- `d77416812` — `autoradio: fresh-first ranking and dated candidates stop old stories crowding news (orange; rollback: revert)`
- `fcceb6995` / amended goal doc — K17 goal file.
- `c9b250b83` — record Autoradio 0 replacing Cobalt chrome in K17.
- `4ed888f31` — record Texture code/data identity ruling and T0 station in K17.

### Old-story playback fix (`d77416812`)

Root cause: after K9 WM6 retired subjective 1–10 importance, the phone still ranked front candidates with a default importance of 5 plus unbounded source-depth lift, ignored `prominence`, and sent no story dates to the desk prompt. Older high-source stories could outrank fresh news and get full-text candidate slots. Live front rows currently carry no `prominence` because no producer writes it into the front-importance scores file yet; recency fallback is what runs live.

Changes:
- `paper-model.ts` / `paper-layout.ts` / `radio-bridge.ts`: rank by prominence with recency fallback, demote promo/title demotions, put stories updated within 24h before older stories for radio, never use retired importance.
- `radio-writer.ts`: candidates carry `updated_at`; candidate ordering is fresh-first.
- `api_autoradio_programme.go` / `api_autoradio_programme_input.go`: validate RFC 3339 `updated_at`, render `updated: YYYY-MM-DD HH:MM UTC (N hours/days ago)` in the prompt.
- `autoradio_programme.md`: explicit freshness rules — lead with newest news/development/angle, never present day-old stories as new, don't let old background crowd out fresher candidates.
- `docs/changes/2026-12-20-autoradio-freshness-rank-and-candidate-age.md` records why/proof/undo.

Proof so far:
- `bun test paper.test.ts radio-writer.test.ts radio-listening.test.ts radio-writer-listening.test.ts radio-front-fill.test.ts radio-never-waits.test.ts radio-resume.test.ts` → 105 pass.
- Focused `go test -mod=mod ./internal/agentcore -run 'TestF2_|TestF3_CandidateBounds|TestF36|TestL1_|TestF44'` pass; `go test -mod=mod ./internal/appdesk` pass.
- `check-entries`, `check-goal-files` (88 files), `check-doc-standing` pass.
- Not proved: staging deploy, real iPhone request showing fresh-first dated candidates, listener output. The full `go test -mod=mod ./internal/agentcore ./internal/appdesk` run hit its 600s timeout in a pre-existing heavy `run_memory_thread_test`/httptest goroutine dump; focused package tests pass.

## Graph-learning review summary

- K9 WM0–WM8 all landed on `main` and deployed to staging Dec 16, but only WM0, WM1 and WM4 are proved. WM2/WM3/WM5–WM8 are landed with tests/partial live receipts.
- Remaining live gaps from K9: WM5 tree had 0 beats in live d@e inspection; WM6 had 0 prominence events/self-citation; WM7 carry weight remained fallback (0 settled chains); My notebook revision edit returned 409; L6 chaos `--execute` aborted pre-flight `paper_health 000`.
- Dec 19 additions: sparse beat graph 3a landed; lifecycle/split/dormant/value-forecast commit `eb03807b5` is on main but still marked pending review/staging proof with no observed split/fold; Autoradio K9 mirror, story-to-story citations/related stories, and Autopaper accretion guard landed; docs current-architecture statuses still say some are “built on lane” despite being on main.
- Autopaper accretion guard is relevant to old-story symptoms: old publications were growing by appending new sentences/sources (example 769 → 3,808 words, 198 versions), making old stories look like fresh updates while burying newer angles.
- `prominence` is read by frontrank/frontend/ask ranking but still has no producer writing it into `scores.json`; a0/Choir front consumers should not assume live prominence exists yet.

## Direction recorded from the owner

- Kobo is a thin client; consequential AI, TinyVoca/TTS, Autoradio selection/DJ/learning and shared ontology stay server-side in go-choir. Exception: on-device media fetch/relocation where DAI/attribution requires one request from the listener's IP.
- Kobo has no chat app; interaction is the Autoradio desk, prompt chatbox, voice prompts that enter the desk, and generated speech.
- **Replace Cobalt launcher/chrome with our own single Autoradio app, Autoradio 0 (a0).** Same UX as mobile: Simplex opens viewpoints; prompt bar opens chatbox; dual voice modes; spaces for email appagent, shows, recording and distribution; no broken back button.
- **All viewpoints are Textures in Exact with one identity for code and data** (recorded in K17 as T0). Notebook should be a Texture with a typed Exact contract/state view plus text fallback, not forced into a plain-text-only format. Email can be a Texture contract over mail records/thread views; Mail appagent owns drafts/send and privacy/capability filters. On-device a0 renders an Exact subset or precompiled screen DSL/text projection keyed by the same Texture revision hash.
- Local small-model/tinier-voca work should let the same Kobo earn hardware credits over time; published perspectives earn source rewards.

## Known gaps and next moves

1. **Verify a0 on device**: open the **Autoradio 0** menu entry; check Simplex menu paging, opening each viewpoint, chatbox keyboard submit/cancel, voice toggle and Back rows. Restore old launcher by running `/mnt/onboard/.adds/cobalt/start-cobalt.sh` if needed.
2. **Do not rebuild/deploy Cobalt package until `START_SCRIPT` and `INSTALLED_PACKAGES` are package-tested/deployed carefully**; source tests pass, but the device currently only has edited `start.sh`, not a newly built package.
3. **Wire a0 to the server**: implement the S2 go-choir thin-client Autoradio programme/queue/speech API and audio cache; hook a0 Simplex viewpoints to real Texture render bundles; hook Listen/Talk to the Choir computer and tinier-voca later.
4. **Land the freshness fix**: one-seat orange review, staging deploy, and a real programme request showing fresh-first dated candidates; consider adding a front-scores writer for `prominence` or explicitly documenting recency fallback.
5. **Implement T0 Texture unification**: define the Texture revision contract/render-bundle schema for notebook, email appagent, shows, agents and people; support Exact subset/on-device precompile and text fallback; add privacy filtering for mail.
6. **Podcast clip relocation** remains unbuilt on Kobo: Cobalt `Task::Fetch` max 4 MiB vs ~7.5 MB ±240 s window; needs a single-response streaming fetch-to-shelf primitive, fingerprint locator benchmarked on ARMv7, exact cut bytes and Keep-listening tail reuse.
7. **Two-way/multiway radio** (voice prompts into the desk, generated speeches to other agent-users) waits until Autoradio learning is solid; keep Kobo touch-only/no chat UI.

## Key files

- Cobalt: `examples/a0/src/main.rs`, `examples/a0/Cargo.toml`, `examples/a0/cobalt-app.json`, `crates/kobo-cli/src/main.rs`, `tools/generate-app-pages.mjs`, `crates/kobo-cli/src/ui/store-listing.json`.
- go-choir: `mobile/AutoradioLab/paper-model.ts`, `paper-layout.ts`, `radio-bridge.ts`, `radio-writer.ts`, `internal/agentcore/api_autoradio_programme.go`, `api_autoradio_programme_input.go`, `internal/appdesk/firstparty_prompts/autoradio_programme.md`, `docs/changes/2026-12-20-autoradio-freshness-rank-and-candidate-age.md`, `docs/definitions/choir-kobo-thin-client-and-autoradio-2026-12-20.md`.
- Device rollback: `/mnt/onboard/.adds/cobalt/start-cobalt.sh`; old binaries remain as `kobo-launcher` and `kobo-choir`; old `start.sh` behavior restored by replacing `kobo-a0` with `kobo-launcher` in `/mnt/onboard/.adds/cobalt/start.sh`.

## KOReader pivot and QA state (2026-12-20, later)

- Official KOReader v2026.07.1 Kobo release is installed at `/mnt/onboard/.adds/koreader` (SHA-256 of staged zip `0f36a62ce73b12516f969e4ad7862cc06920afb03c7bd4db29a0d990bdd84b2f`), with NickelMenu entry `/mnt/onboard/.adds/nm/koreader` and `ExcludeSyncFolders` in `.kobo/Kobo/Kobo eReader.conf`.
- A first `a0.koplugin` is installed at `/mnt/onboard/.adds/koreader/plugins/a0.koplugin` (source: `/Users/wiz/Dev/a0-koreader/a0.koplugin`). It ports the a0 shell onto KOReader widgets: Simplex Viewpoints menu, Ask chatbox via `InputDialog`, Listen/Talk toggle, explicit Back buttons, and local placeholder viewpoints. There is no network/speech/local-model call yet.
- QA bootstrap patch `/mnt/onboard/.adds/koreader/patches/2-a0-autostart.lua` opens a0 automatically on KOReader start. The device was launched over SSH; `crash.log` confirms `a0: plugin initialized` and `a0: home shown` with no a0/Lua error. Interactive QA on the panel (buttons, Back, chat input, voice toggle) remains to be done by the person at the device. Remove that patch to return KOReader to its normal file browser; remove `.adds/nm/koreader` to hide the menu entry.
- The fixed Cobalt `kobo-a0` binary (`844f5931a80d09b28f3798e820b8605f2d5ee659e0a125173232c28c02b51285`, app id `a0`) was copied over USB to `/mnt/onboard/.adds/cobalt/bin/kobo-a0` as the Cobalt fallback; `start.sh` still points at it, and `start-cobalt.sh` restores the old launcher.
- Device is still USB-tested only for the Cobalt fix; KOReader is running on the panel now via SSH launch. Do not assume Cobalt a0 UI is QA'd just because the binary was copied.

## Direction reset after first a0 look (2026-12-20)

- The first Cobalt `a0` presentation shell and the KOReader `a0.koplugin` were evaluated on the Kobo and are being discarded as product surfaces: they are mostly presentation with no real content/network/voice wiring yet, and auto-opening the plugin made the device hard to leave. Remove `/mnt/onboard/.adds/koreader/patches/2-a0-autostart.lua` and `.adds/koreader/plugins/a0.koplugin` (or reboot to return to stock reader) before further use.
- KOReader is a strong foundation/reference for e-ink device handling and reading (refresh, input, reader formats), but it is a dense reader application, not the desired Choir OS UX. Choir OS is aimed at an **e-ink tablet** product, not a Kobo-specific presentation app.
- Next architecture work: define Choir OS as an e-ink tablet shell (Autoradio-first home, Simplex viewpoints as real Textures, prompt/chatbox, dual voice modes) and decide prototype target (Android e-ink tablet running Exact shell vs custom Linux e-ink build using KOReader/reader components selectively). Kobo N365 stays a dev/reference device.

## Overnight mission update (2026-12-20, device connected over USB)

- The KOReader `a0.koplugin` and `/mnt/onboard/.adds/koreader/patches/2-a0-autostart.lua` were removed from N365 over USB; KOReader v2026.07.1 remains installed as a normal reader.
- Device Cobalt `/mnt/onboard/.adds/cobalt/start.sh` now presents the real Choir/Autopaper app `kobo-choir` (`9c23bbe59c34672664777d3312a270ed06a2b231c241178c8de2a05fa253edd3`, deployed 2026-12-20) directly, and the NickelMenu label was changed from `Autoradio 0` to `Choir`. `start-cobalt.sh` remains the old-launcher rollback. The discarded `kobo-a0` presentation binary remains on device only as fallback.
- Owner overnight direction for K17: make the Kobo as useful as possible with the Choir platform; **Autopaper as a physical newspaper** for waking up instead of surveillance media is the anchor; cherish N365 now and scale e-ink hardware later; the thinner the client the better. Do not skip ads: an ad or two is fine, prefer more/better content with ads over less/worse content or excess resource use. One narrowly scoped on-device voice model is allowed only where podcast time matching requires it; general AI/TTS/DJ/learning stay on the Choir computer.
- Fresh first slice is P0: real Autopaper physical-newspaper flow on N365 via the existing `kobo-choir` HTTPS app (verify direct launch, current front/section/story/source, refresh, Back/exit, stock reader return), then S0 freshness landing and S2 server programme/queue/speech API. Full mission is `go-choir/docs/definitions/choir-kobo-thin-client-and-autoradio-2026-12-20.md` (registered in the campaign as K17).
- S3 first slice (2026-12-20): `kobo-policy` now allows the Choir key only on `GET /api/autoradio/thin/programme`, `/api/autoradio/thin/queue`, and `/api/autoradio/thin/speech/<id>` (same `choir.news` origin, id bounded to `[A-Za-z0-9_.-]{1,64}`); `kobo-choir` home now has an **Autoradio** view reading `/api/autoradio/thin/programme?recent=3` and showing on-air/queue titles, state/kind, estimate, story age, source label, caption detail and whether server speech is configured. New binary hashes are deployed as `/mnt/onboard/.adds/cobalt/bin/{kobo-choir,kobod}` with `.prev` backups; the active running session still uses the old inodes until next launch. Not yet wired: server speech playback via shelf/audio player, queue pagination via `/thin/queue`, ETag/304 revalidation, clip relocation/DAI, and device visual QA of the new Autoradio screen.
- Newspaper mode V1 (2026-12-21): opt-in newspaper mode added to `kobo-read`/`kobo-bookview` (serif `reading(true)`, existing pagination/images/formulas, no `page_turns`/`reading_menu`, bars reserved during repagination, every link exposed as a reader action with target lookup) while stock `BookView` behavior stays the default for EPUB/PDF/files. `kobo-choir` now opens stories in that mode: persistent 5-slot bottom `nav_bar_marked` (`Prev`, `Stories`, `Related`, `Radio`, `Next`; `Stories` marked as current; `Next` at the right edge, `Prev` at the left edge), top bar title + `Aa` only, `Prev` on page 1 / `Next` on last page move through the current paper list, and a `(route, page)` reading stack backs inline/Related story navigation. Source refs are no longer flattened: `[n]` stays an inline link to `View::Source`, which shows "Read story" when the source has a route (parsed from `data-route`/`data-kind` or own-host URL fallback); `texture-story-ref` / `data-route` hrefs are preserved for inline story links. Tests: `kobo-choir` 13, `kobo-read` 192+1 article+3 foot, `kobo-bookview` 50, `kobo-policy` 236.
- Swipes (2026-12-21): `kobo-hal::gesture::SwipeTracker` classifies quick horizontal releases (`|dx| >= 70px`, `|dx| > 2*|dy|`, <=700ms; `Swipe::Left` for finger right-to-left, `Swipe::Right` for finger left-to-right). `kobod` feeds it with the same touch stream and clock as `HoldTracker`; a classified swipe suppresses the tap and is sent to the app as an ordinary `Message::Action` with reserved names `kobod.swipe-left` / `kobod.swipe-right` (no protocol version bump; old apps ignore unknown actions). On article pages `swipe-left` is next page/story and `swipe-right` is previous page/story (`newspaper_step`). On `View::Source` either horizontal swipe returns to the exact article page (natural edge-back is left-to-right/`swipe-right`; opposite is also accepted pending owner confirmation). Deployed ARMv7 `kobo-choir` `3729e4f8839e55b9d1a5c60d83f16de861ffbf618f7abc67a1ee74652e68e098` (prev `502d054a...`) and `kobod` `9f2c357d09e943243c1485748113c21c49748d2ae70e30b86d69f69a8dbc9439` (prev `d04971b4...`), `kobod.stock-0.3.78` still preserved; auto-update off. Device visual QA of newspaper mode and swipes is still pending; active session runs old inode until next Choir launch.
