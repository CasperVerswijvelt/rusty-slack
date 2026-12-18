# Phase 0: read-only spike

Branch: `feat/phase-0`. Goal: prove the stack end to end. Sign in once, see the workspace's channels and DMs with unread markers, open one and read its latest messages, all from a native Rune window that starts instantly from the local cache. Phase 0 never changes anything on Slack (no sending, no mark read).

## Scope

In:
- Cargo workspace, gates, CI, the Rune boundary rule, `scripts/run`.
- `slack-api`: read methods only.
- `slack-store`: SQLite cache.
- `slack-auth`: Keychain sessions, `localConfig_v2` parsing, the `rusty-slack-signin` helper.
- `slack-core`: mrkdwn to spans, view rows, cache-first sync, demo data.
- `rusty-slack` app: sign-in screen, sidebar, message list, demo mode, headless snap.

Out (later phases, in this order unless Casper reorders):
- Phase 1: realtime gateway, send/edit/delete, mark read, threads, reactions, older-history paging.
- Phase 2: inline images and files, avatars (sidebar DMs and messages; shares the image loader), custom emoji, notifications, Cmd+K switcher, drafts, custom themes (such as Casper's purple and green), zoom with Cmd + / Cmd - / Cmd 0 (Slack's shortcuts) remembered across restarts (today's `ZOOM_SCALE` becomes its 100% step).
- Phase 3: search, multi-workspace and team picker, presence, typing, Windows and Linux.
- Not planned: huddles and calls.

## Rulings and defaults

- T6 follows Slack desktop's layout and message look, measured from reference shots (see T6 ref). Behaviour parity (shortcuts, unread rules) is planned in phase 1.
- Ruling (Casper): stay close to the official Slack desktop client's UI and behaviour; differ only in being native, fast and light.
- Ruling (Casper): phase 0 supports light and dark mode, following the macOS appearance through Rune's `system_dark`, with Slack's default Aubergine colours per mode. Colours are theme tokens in one place in `crates/app`, each with a light and a dark value from `docs/reference/slack-ui.md`. Casper's own purple and green theme in the shots is recorded as "Casper's theme" only.
- Phase 0 builds the workspace rail, the sidebar and the read-only message list. Composer and thread panel are measured in T6 ref for later phases, not built.
- Default: `rune-kit` (same Rune git repo and pinned rev) may be added to `crates/app` by T6 for `rune_kit::shell::SplitView`; T1 found it is a separate crate.
- Default (open for Casper): the shots look like Slack at about 80% zoom (sidebar row 22.5 px vs Slack's 28). T6 builds at Slack's 100% size: geometry = `slack-ui.md` value / 0.8, through one zoom constant in the theme module, so 80% is a one-line change. The snap check scales the reference the same way.
- T6 is split into T6a (scripts, theme tokens, app shell and Core wiring), T6b (sidebar, rail, message list, states, sign-in screen, test), T6c (snaps, compare script, gate smoke, CI, numbers, Rune gaps). One review and one full gate for the branch.
- Default: T6 also fixes two T1 script gaps: the pre-commit hook gates the main checkout instead of the committing worktree, and `scripts/gate fast` clippy skips the `signin` feature (the helper is never linted).
- Sidebar order: channels alphabetical, then DMs and group DMs by most recent activity. Unread rows bold, mention count as a badge (default).
- Message grouping: same author within 5 minutes hides the header. Day separator when the local date changes (default).
- Opening a channel: cached messages at once, fetch the latest 100, scroll to the bottom (default).
- Users: resolved with `users.info` and cached. After boot, DM and group DM peers are resolved at once, at most 4 requests in flight. Never call `users.list` (it can trigger logouts on Enterprise Grid).
- Requests go to `<team url>/api/<method>` from `auth.test`'s `url`, form-encoded, `token=<xoxc>` in the body, `Cookie: d=<d>`, a current Safari user agent. HTTP 429 or `ok:false, error:"ratelimited"`: wait `Retry-After`, retry once.
- Sign-in: the helper never touches the Keychain. It writes the captured session as JSON to its stdout pipe, the app reads it and saves it. Dev builds are unsigned, so macOS may ask for Keychain access once per new build: accepted in development; signed releases come later (default).
- One workspace in phase 0: the app uses the first team the helper returns; with several stored sessions, the first in `sessions.json`.
- Decide yourself: crate-internal module layout, error shapes beyond the listed variants, colours and spacing, fixture contents.

## Dependencies (all added by T1)

Root `[workspace.dependencies]`, used per crate as listed: `rune` (git, pinned rev; app only), `tokio`, `reqwest` (rustls, no default TLS), `serde`, `serde_json`, `secrecy`, `url`, `thiserror`, `rusqlite` (bundled), `keyring`, `directories`, `chrono`, `chrono-tz`, `emojis`, `wry`, `tao`, dev `wiremock`. T1 commits `Cargo.lock`. Later tasks add no crates; a missing one is raised in their report.

## Tasks

Order: T1. Then T2, T3, T4, T5a in parallel (disjoint crates or modules, own worktrees). Then T5b. Then T6 ref, then T6.

### T1. Workspace, gates, boundary rule
- [x] Done

- Files: `Cargo.toml` (workspace, edition 2024, `resolver = "3"`), `Cargo.lock`, `rust-toolchain.toml` (`1.99.1`, rustfmt, clippy), `crates/{slack-api,store,core,auth,app}` skeletons with the package names from CLAUDE.md and the dependencies above, `scripts/gate`, `scripts/run`, `scripts/install-hooks`, `.github/workflows/ci.yml` (macOS runner, `scripts/gate full`), `crates/app/tests/ui_boundary.rs`.
- Rune: `rune = { git = "https://github.com/anomalyco/rune", rev = "<current dev head sha>" }`, only in `crates/app`. App `main` opens an empty Rune window titled "rusty-slack".
- `scripts/gate fast`: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`. `scripts/gate full`: fast, `cargo test --workspace`, then the demo snap smoke (placeholder until T6; skipped when `RUSTY_SLACK_SKIP_SNAP=1`). The script never calls `heavy-slot`; agents wrap the whole command in it.
- `scripts/run [--demo] [args]`: builds `rusty-slack` and `rusty-slack-signin` (`--features signin`) into the same target dir, then runs the app (`--demo` sets `RUSTY_SLACK_DEMO=1`).
- Test `only_app_depends_on_rune`: runs `cargo metadata`, asserts that no workspace package except `rusty-slack` has a dependency, direct or transitive, whose source is the anomalyco/rune git URL (match the source, not the name: crates.io has an unrelated `rune`).
- Acceptance: `scripts/gate full` green; `scripts/run` builds both binaries; the hook rejects a commit with bad formatting.

### T2. `slack-api` read client
- [x] Done
Model: opus

- Files: `crates/slack-api/src/{lib,client,types,error}.rs`, `crates/slack-api/tests/*.rs`, synthetic fixtures in `crates/slack-api/tests/fixtures/` (no real workspace data). One line per web-only method in `docs/decisions.md` (`client.userBoot`, `client.counts`) and one for the `users.list` ban.
- Interface:
  ```rust
  pub struct Session { pub token: SecretString, pub d_cookie: SecretString }
  pub struct Client;
  impl Client {
      pub fn new(session: Session, api_base: Url, user_agent: &str) -> Self;   // api_base = <team url>/api/
      pub fn with_max_retry_wait(self, max: Duration) -> Self;                 // tests set it small
      pub async fn auth_test(&self) -> Result<AuthTest>;     // user_id, team_id, team, url
      pub async fn user_boot(&self) -> Result<UserBoot>;     // self user, team, channels, ims, mpims
      pub async fn counts(&self) -> Result<Counts>;          // per conversation: has_unreads, mention_count, latest
      pub async fn conversation_history(&self, channel: &str, limit: u32, cursor: Option<&str>) -> Result<HistoryPage>;
      pub async fn user_info(&self, user: &str) -> Result<User>;
  }
  pub enum Error { InvalidAuth, RateLimited { retry_after: Duration }, Slack { code: String }, Http(..), Decode(..) }
  ```
- `client.userBoot` and `client.counts` are undocumented: model the fields from korotovsky/slack-mcp-server (`client_boot.go`) and wee-slack (`slack/slack_api.py`); optional where unsure, unknown fields ignored.
- Tests: `sends_token_in_form_body_and_d_cookie`, `invalid_auth_maps_to_invalid_auth`, `rate_limited_retries_once_after_retry_after`, `rate_limited_twice_returns_error`, `ratelimited_body_error_is_rate_limited`, `history_parses_messages_and_next_cursor`, `user_boot_parses_channels_ims_and_mpims`, `counts_parses_unreads_and_mentions`, `error_and_debug_output_never_contain_token_or_cookie`. Fixtures use `Retry-After: 0` or 1 with a small max wait.
- Acceptance: tests green against `wiremock`; no network in tests.

### T3. `slack-store` cache
- [x] Done

- Files: `crates/store/src/{lib,schema,records}.rs`, `crates/store/tests/`.
- No dependency on `slack-api`: own record types; `slack-core` maps. `Store` is `Send`; callers wrap it in a `Mutex`.
- Interface:
  ```rust
  pub struct Store;
  impl Store {
      pub fn open(path: &Path) -> Result<Store>;   // creates, or resets on schema version mismatch
      pub fn open_in_memory() -> Result<Store>;
      pub fn put_workspace(&self, w: &WorkspaceRecord) -> Result<()>;
      pub fn workspace(&self) -> Result<Option<WorkspaceRecord>>;
      pub fn put_conversations(&self, c: &[ConversationRecord]) -> Result<()>;   // includes unread, mentions, latest_ts, dm peer id
      pub fn conversations(&self) -> Result<Vec<ConversationRecord>>;
      pub fn put_users(&self, u: &[UserRecord]) -> Result<()>;
      pub fn users(&self, ids: &[String]) -> Result<Vec<UserRecord>>;
      pub fn put_messages(&self, channel: &str, m: &[MessageRecord]) -> Result<()>;  // upsert by (channel, ts)
      pub fn latest_messages(&self, channel: &str, limit: usize) -> Result<Vec<MessageRecord>>;  // oldest first
  }
  ```
- Cache file `<data dir>/cache-<team_id>.sqlite`; the caller passes the path.
- Tests: `schema_version_mismatch_resets_cache`, `put_messages_upserts_by_ts`, `latest_messages_returns_last_n_oldest_first`, `conversations_roundtrip_with_counts`.
- Acceptance: tests green; no secret fields in any record type.

### T4. `slack-auth` sessions and sign-in helper
- [x] Done
Model: opus

- Files: `crates/auth/src/{lib,session,keychain,local_config,user_agent}.rs`, `crates/auth/src/bin/rusty-slack-signin.rs` (`required-features = ["signin"]`; `wry` and `tao` optional behind `signin`), tests. One line in `docs/decisions.md` for the Keychain format.
- Interface:
  ```rust
  pub const SAFARI_USER_AGENT: &str;   // also passed to slack_api::Client::new by core
  pub struct StoredSession { pub team_id: String, pub team_name: String, pub team_url: Url, pub token: SecretString, pub d_cookie: SecretString }
  pub trait SessionStore { fn save(&self, s: &StoredSession) -> Result<()>; fn load_all(&self) -> Result<Vec<StoredSession>>; fn delete(&self, team_id: &str) -> Result<()>; }
  pub struct KeychainStore;  // service "rusty-slack", account = team_id, secret = JSON {token, d_cookie}; id, name and url (no secrets) in <data dir>/sessions.json
  pub struct MemoryStore;    // for core tests
  pub fn parse_local_config(json: &str) -> Vec<TeamToken>;   // localConfig_v2.teams -> id, name, url, token
  pub fn run_signin_helper(helper: &Path) -> Result<Vec<StoredSession>>;   // spawns the helper, reads its stdout JSON
  pub fn helper_path() -> PathBuf;     // `rusty-slack-signin` next to the current executable
  ```
- Helper: window 480x720 on `https://app.slack.com/signin` with `SAFARI_USER_AGENT`. Every second it reads `localStorage.getItem('localConfig_v2')` via script and the `d` cookie via wry's cookie API (HttpOnly, domain `.slack.com`; verify the API returns it). When both exist it writes `{"teams":[{id,name,url,token,d_cookie}]}` to stdout and exits 0; nothing else goes to stdout and nothing secret to stderr. Window closed: exit 1.
- Tests: `parse_local_config_extracts_all_teams`, `parse_local_config_skips_teams_without_token`, `stored_session_debug_redacts_secrets`, `helper_output_parses_into_sessions`.
- Acceptance: tests green; `scripts/run` builds the helper. The real sign-in is Casper's live check (agents never sign in).

### T5a. `slack-core` mrkdwn and view rows (no I/O)
- [x] Done

- Files: `crates/core/src/{lib,mrkdwn,view,emoji_alias}.rs`, tests.
- Interface:
  ```rust
  pub fn parse_mrkdwn(text: &str, names: &impl NameLookup) -> Vec<Span>;
  pub trait NameLookup { fn user(&self, id: &str) -> Option<String>; fn channel(&self, id: &str) -> Option<String>; }
  pub fn message_rows(msgs: &[MessageRecord], names: &impl NameLookup, tz: chrono_tz::Tz) -> Vec<MessageRow>;
  pub fn sidebar(convs: &[ConversationRecord], names: &impl NameLookup) -> Vec<SidebarSection>;
  pub struct SidebarSection { pub title: String, pub rows: Vec<ChannelRow> }
  pub struct ChannelRow { pub id: String, pub name: String, pub kind: ChannelKind, pub unread: bool, pub mentions: u32 }
  pub struct MessageRow { pub ts: String, pub author: String, pub time_label: String, pub day_separator: Option<String>, pub show_header: bool, pub spans: Vec<Span>, pub edited: bool, pub reply_count: u32 }
  pub enum Span { Text { text: String, style: TextStyle }, CodeBlock(String), Link { url: String, text: String }, UserMention { id: String, name: String }, ChannelMention { id: String, name: String }, Emoji { name: String, unicode: Option<String> } }
  ```
- Emoji: `emojis` crate plus a small Slack alias table (`+1`, `thumbsup`, `-1`, skin tone suffixes `::skin-tone-N`). Unknown names render as `:name:` text.
- Uses `slack-store` record types (T3 defines them; T5a starts from T1's skeleton and the T3 interface above, and rebases on T3 before landing).
- Tests: `mrkdwn_bold_italic_strike`, `mrkdwn_code_spans_and_blocks_are_not_formatted_inside`, `mrkdwn_links_with_and_without_label`, `mrkdwn_mentions_resolve_names`, `mrkdwn_unescapes_entities`, `mrkdwn_emoji_shortcodes_aliases_and_unknown`, `rows_group_same_author_within_five_minutes`, `rows_insert_day_separator_on_local_date_change` (a DST date in `Europe/Brussels`), `sidebar_orders_channels_alpha_and_dms_by_recency`, `dm_row_uses_display_name`.
- Acceptance: tests green; no Rune, no I/O.

### T5b. `slack-core` sync and demo
- [x] Done
Model: opus

- Files: `crates/core/src/{sync,source,demo}.rs`, tests.
- Interface:
  ```rust
  pub trait SlackSource: Send + Sync {   // impl for slack_api::Client and a test fake
      async fn auth_test(&self) -> Result<AuthTest>;
      async fn user_boot(&self) -> Result<UserBoot>;
      async fn counts(&self) -> Result<Counts>;
      async fn conversation_history(&self, channel: &str, limit: u32, cursor: Option<&str>) -> Result<HistoryPage>;
      async fn user_info(&self, user: &str) -> Result<User>;
  }
  pub enum Source { Session(StoredSession), Demo }
  pub struct Core;
  impl Core {
      pub fn start(data_dir: PathBuf, source: Source, tz: Tz, on_change: impl Fn() + Send + Sync + 'static) -> Core;   // own tokio runtime thread
      pub fn view(&self) -> Arc<ViewState>;
      pub fn send(&self, cmd: Command);
  }
  pub enum Command { OpenChannel(String), Refresh }
  pub struct ViewState { pub status: Status, pub workspace_name: String, pub sections: Vec<SidebarSection>, pub selected: Option<String>, pub channel_title: String, pub messages: Vec<MessageRow> }
  pub enum Status { Loading, Ready, Offline, SignedOut, Error(String) }
  ```
- Sync: start publishes cached state, then `auth_test`, `user_boot`, `counts`, resolves DM peers (4 in flight), writes the store, publishes. `OpenChannel`: cached messages, fetch 100, resolve unknown authors, write, publish. `InvalidAuth` sets `SignedOut`. Network error with cached data sets `Offline`.
- Demo: generated in code, deterministic: 4 channels, 3 DMs, `#firehose` with 10,000 messages covering every span kind. Demo state is built synchronously in `start` with `#firehose` selected, so the first `view()` is complete.
- Tests: `start_publishes_cache_then_network`, `invalid_auth_sets_signed_out`, `network_error_with_cache_sets_offline`, `open_channel_shows_cache_then_fetched`, `demo_start_is_complete_and_selects_firehose`.
- Acceptance: tests green with the fake source; no Rune.

### T6 ref. Slack desktop reference
- [x] Done

- Files: `docs/reference/slack-ui.md`, `docs/reference/slack-behaviour.md`, `.gitignore` (`/reference-shots/`), two decision lines in `docs/decisions.md` (UI parity, light/dark with default colours).
- Input: Casper's shots in `reference-shots/` (gitignored, never committed, real workspace content): `channel-dark.png` (Retina 2x, 1470x1720 px = 735x860 pt), `thread-dark.png` (thread opened full width), `channel-light.png`. Sidebar uses Casper's own theme (purple, green selected row).
- `slack-ui.md`: window size and scale; every column width (rail, sidebar, message pane); row heights (sidebar row, message with and without header, day separator); avatar size; font sizes and weights; paddings; in px at 1x with axis names. Colours: Casper's theme from the shots, and Slack's default Aubergine light and dark from public sources. Layout notes for the workspace rail (Home, DMs, Activity, Files, More), sidebar sections (Unread messages, Threads, Drafts & sent, Starred, Channels, Direct messages), the thread side panel, the composer. Only numbers and structure: no names or message text from the shots.
- `slack-behaviour.md` (for phase 1): keyboard shortcuts, the "New messages" divider, marking read, the "Unread mentions" jump pill.
- Every source has a URL.
- Acceptance: both docs exist with numbers in px at 1x; `git check-ignore reference-shots/x.png` succeeds; no shot is tracked.

### T6. `rusty-slack` app
- [x] T6a done
- [x] T6b done
- [x] T6c done

- Files: `crates/app/src/{main,ui/*}.rs`, `scripts/gate` (fill the snap smoke).
- UI task check:
  - User goal: sign in, then read any channel or DM.
  - Screens: sign-in (button runs the helper via `slack_auth::run_signin_helper`, saves the sessions, restarts `Core` on the first team), main window 1200x800: 260 px sidebar (workspace name, Channels and Direct messages sections), message pane (channel title, virtual message list stuck to the bottom).
  - States: loading (placeholder rows), empty ("Select a channel"), ready, offline (thin banner "Offline, showing cached messages"), signed out (back to sign-in), error (banner with the message), long (10,000 rows in `#firehose`), scrolled (position kept while new data arrives). No animation in phase 0.
  - Components: `rune_kit::shell::SplitView`, `El::virtual_rows`, `rich()` with `selectable(true)`. `on_change` from `Core` wakes the UI through Rune's `AppHandle`.
- `RUSTY_SLACK_DEMO=1` uses `Source::Demo`. `--snap <png>` captures headless. Check whether a GitHub macOS runner can snap; if not, CI sets `RUSTY_SLACK_SKIP_SNAP=1`.
- Test: `opening_a_channel_shows_its_messages`, Rune `Runtime` harness on demo data.
- Measure and report (baseline, no budget yet): idle RSS in demo mode with `#firehose` open, cold start to first frame, frame time while scrolling (report "unmeasured" if Rune has no frame stats).
- Report Rune gaps found: variable-height rows, colour emoji, links in `rich()`, cross-thread wakeups. A gap is a finding, never a workaround in `slack-core`.
- Layout and colours from `docs/reference/slack-ui.md` (depends on T6 ref): workspace rail, sidebar, message list; theme tokens with light and dark values in one place; follows `system_dark`.
- Test `demo_snaps_light_and_dark` if Rune can force the appearance headless; otherwise report how both modes were checked.
- Acceptance: demo snaps in light and dark show the rail, the sidebar and `#firehose`; a script compares the demo snap against `docs/reference/slack-ui.md` (column widths, row heights, avatar size within 1 px); `scripts/gate full` green including the snap smoke; numbers reported.

## Checks

All on this Mac. Agents: tests, the demo snap, the baseline numbers. Casper at phase close: sign in with a workspace of his choice, browse, judge the feel.

## Preflight notes

- Rune pins toolchain 1.99.1; rustup installs it on first build.
- Unverified in Rune, checked by T6: see its gap list.

## Review

Round 1 at e25513a (areas: correctness, security, architecture, UI). All findings sent to one fix wave (split A auth/api, B core/store, C app), so no verify or judge. Round 2: full review (fix touches sync).
- B1 helper uses persistent WebKit store: token and cookie on disk, stale re-sign-in loop. Fix A.
- M1 helper reads localConfig_v2 on any origin; team url not validated (https, slack.com). Fix A.
- M2 messages deleted on Slack stay in cache. Fix B.
- M3 Error status sticky, no retry, technical copy. Fix B (core) and C (Retry control).
- M4 sidebar does not scroll. Fix C.
- M5 unused theme tokens and constants. Fix C.
- Minors fixed: redirects off and https only, API base from auth.test url (A); stale conversations pruned, bot names, busy_timeout, system tz in core (B); empty channel copy, signed-out reason, sign-in sizes via zoom, sidebar loading rows, `--theme` in CLAUDE.md, MemoryStore unused (C/A).
- Minors closed or filed: inert rail items match Slack's look (closed, wired in later phases); strike-through is a Rune gap (closed, reported); mention highlight for self only (issue); user names never refresh (issue, phase 1 realtime); CI snap probe (issue); mrkdwn O(n^2) on long marker lines (issue).
- Round 2 at f99d7ad (full gate green): B1, M1 to M5 and the fixed minors confirmed fixed. New major R2-M1: the helper's origin check calls `webview.url()`, which panics in wry when WKWebView has no URL (failed first load offline). Fix D removes the call and relies on the in-page origin check; then one independent verifier.
- Follow-ups filed at landing (issues): concurrent history fetches of one channel can drop a fresh message until the next open; sign-in failure text is raw; plus the four issues above.
- Graded A- after round 2 (0 blockers, 0 majors, 5 open minors filed or closed). R2-M1 fixed in c5beeea, verified. PR #7. Issues: #1 to #6. Remaining: Casper's live check (real sign-in, feel) on scripts/run, then plan close (delete this file, cleanup).

## Fix round 1 (from Casper's live check)

F1 and F2 run in parallel (auth vs app), own worktrees, then one review, push to PR #7, report; Casper re-checks live.

### F1. Sign-in never completes
- [x] Done
Model: opus

- Symptom: after login Slack shows its "Launching <workspace>" desktop handoff page (`https://<team>.slack.com/ssb/redirect`); `localConfig_v2` is never written; the helper waits forever.
- Fix: block the `slack://` handoff navigation; when the `d` cookie is present and the page is not app.slack.com/client, navigate to `https://app.slack.com/client`; fallback token from boot HTML, regex `"api_token":"(xoxc-[^"]+)"` (as rusq/slackdump `auth/token.go`), used when `localConfig_v2` stays empty 10 s after the cookie; no token 60 s after the cookie: show an error in the window.
- Tests (pure logic): `handoff_url_is_detected` (ssb/redirect, `slack://`, app.slack.com/client), `api_token_extracted_from_boot_html`, `helper_gives_up_after_timeout` (injected clock).
- Acceptance: tests green. Real sign-in is Casper's re-check.

### F2. Motion rules and the sign-in button
- [x] Done

- Symptom: "Sign in to Slack" animates wider while its label switches at once and overflows.
- Ruling (Casper): `docs/motion.md` with his motion rules adapted to desktop; one `Motion` token module in crates/app (durations instant 1 µs, short 150, medium 250, move 400 ms; curves curve, fade, move, follow); fade-through switcher component; reduce motion via macOS setting through `Motion::fade_of` / `Motion::move_of`; unasked motion goes to Casper as a question.
- Rule test `no_literal_durations_outside_motion`.
- Apply: sign-in label swaps through the switcher; loading, ready, offline, error states and banners fade through; opening a channel swaps instantly (deliberate, like Slack).
- Decision line: `- 2026-12-18 · Motion follows docs/motion.md (Casper's motion rules, adapted to desktop) · subtle fades and size changes, one token module, enforced by a test`
- Acceptance: rule test green; tests pin the sign-in swap timing (label opacity at 0, 125, 250 ms, width at 250 ms) with Rune `Runtime` frame stepping. Casper judges the feel live.

### F3. Hover states and pointer cursor
- [x] Done

- From Casper's live check (sign-in worked via "use Slack in your browser", confirming F1's diagnosis): clickable items show no hover effect and no pointer cursor.
- Fix: one shared clickable wrapper in `crates/app` giving Slack's hover treatment and the macOS pointing-hand cursor; used by sidebar rows, rail items, the sign-in button and message links. Hover colours light and dark as theme tokens from `docs/reference/slack-ui.md` (measure or research and add any missing). Hover background fades in over `Motion::SHORT` (150 ms).
- Tests: none (colours, cursor).
- Acceptance: demo snaps unchanged except hover (a snap with the pointer over a sidebar row if Rune's harness can place it). Casper judges live.
- Runs after G2 (same files as F2), rebased on it. Not now: older history on scroll up (phase 1), inline images and avatars (phase 2).

### F4. Display name "Rusty Slack"

- [x] Done

- Ruling (Casper): display name "Rusty Slack" for the window title, `Rusty Slack.app` (CFBundleName, CFBundleDisplayName), the menu bar app menu, the sign-in screen, the README title. Unchanged: repo, crate and binary names (`rusty-slack`, `rusty-slack-signin`), Keychain service (changing it signs Casper out).
- Decision line: `- 2026-12-18 · App display name "Rusty Slack"; icon is an original Slack-inspired mark, never Slack's logo · Slack's logo is a registered trademark`
- No icon now (Casper picks from mockups later). Runs after F3.

### F5. App icon "Rust hash"

- [x] Done

- Casper picked concept A. Commit the approved SVG as `crates/app/assets/icon.svg` (geometry and colours as given; only padding and shadow adjusted to Apple's macOS icon grid: about 10% transparent margin, subtle drop shadow).
- `scripts/make-icon`: repeatable, generates `AppIcon.icns` (16 to 1024, with @2x) via `iconutil` and a non-Homebrew rasterizer (e.g. a small Rust bin using `resvg`, a new crate scoped to the tool). Commit the `.icns`.
- Wire into the bundle (CFBundleIconFile) and the Rune app or window icon if supported, so the Dock shows it under `scripts/run`.
- Acceptance: running the script twice gives an identical file (or the difference explained); a 256 px render reported; how the Dock icon was checked.
- Decision line: `- 2026-12-18 · App icon: "Rust hash", an original rounded # of four rust-toned capsules (crates/app/assets/icon.svg)`
- Runs after F4.

### Fix round 1 review

Round 1 at b89e355 (F1 86fa189, F2 b89e355). Major: sign-in note (cancelled, failed, session ended) pops in without a fade and the column jumps. Minors: banner and body below do not share one motion; first fast load fades where the rule says instant; rule test blind spots (wrapped args, Spring::new, field assignment); motion.md misses HALF_MEDIUM; helper page script can be forged by page JS overriding builtins; timeout exit maps to "cancelled"; Grid hosts with a dotted subdomain skip the fallback; boot HTML token and team id not paired. All sent to one fix wave (G1 auth, G2 app).
- Round 2 at 7e3fb1d: all fix-round findings confirmed fixed. Review of F3 to F5 and the motion doc (7e3fb1d..6a8325b): blocker, `scripts/run` cp over existing bundle binaries makes macOS SIGKILL them after a rebuild (reproduced). Minors: sign-in title and hint lack the column's frame_motion; one-line `pointer` helper; make-icon in default workspace builds; "Sign-in failed:" prefix moved into stored error. Closed: rail items get hover as Casper asked and stay inert until later phases; links underline on hover like Slack. Fix wave H, then a verifier, then push.
- Graded A after round 2 (blocker fixed in d920b5f and verified; 0 majors; 2 minors closed). Pushed to PR #7. Remaining: Casper's live re-check (sign-in, motion, hover, name, icon) on scripts/run, then plan close (delete this file, cleanup).

## Fix round 2

### F6. Controls that don't work yet look disabled
- [x] Done
- Ruling (Casper): a control without a working action renders disabled (dimmed with Slack's disabled styling, no hover, arrow cursor) through the clickable wrapper's `None` action; applies now and later. Rail items other than Home use it. Motion slide rule kept as worded.

### F8. Sidebar resize limits
- [x] Done
- From Casper's live check: dragging the sidebar fully closed left no way to reopen it. Drag stops at a min and max width from Rune's pane range (`PaneState::range`); the limits are derived, not Slack's measured values. Cmd+Shift+D hides and shows it over `Motion::MEDIUM`; nothing persists the width, so a relaunch recovers.

### F7. Real workspace shows no channels; startup blocks 9 s
Model: opus
- [x] F7a done
- From Casper's live check (real session): empty sidebar; `init blocked 8726 ms` on the main thread.
- F7a (code side, no session): startup off the main thread with cached state first; real-shaped userBoot and counts models and sidebar filter; decode mismatch shows the error state; read-only shape probe `slack-probe`; headless agent runs.
- F7b (pending Casper): run `slack-probe` with his saved session (Casper chose "Agent may use my session": read calls only: auth.test, client.userBoot, client.counts, optionally conversations.history on one channel; record only shapes, field names, counts and error codes; never message text, names, token or cookie; nothing writes to Slack; fixtures stay synthetic). The Keychain read may prompt on his screen, so the session is told before it runs; no retry loop.

### Fix round 2 review
- Round 1 at 521b2f5: 1 major (F8 width clamp in slack-core was dead code, Rune's pane range clamps) and minors (Unreadable on a valid empty sidebar, Keychain failure shown as sign-in, preview and loaded team mismatch, DM ids flashing before cached names, probe printing lower-case map keys, scripts/run session use under Claude Code, F8 text, Client::raw), all fixed in 160dd37 and confirmed in round 2. Graded A (0 blockers, 0 majors, 1 minor closed: the probe still prints keys of tiny maps with plain lower-case keys; F7b redacts any key that is not a known field name before recording). Issue #8: measure Slack's real sidebar min and max.
- Remaining: F7b (run `cargo run -p slack-probe` with Casper's session once he is ready for a Keychain prompt), then Casper's live re-check, then plan close.
