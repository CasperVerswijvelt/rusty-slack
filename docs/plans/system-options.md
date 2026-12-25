# System options (piece 19)

Goal: a user can start the app at login, choose where downloads go, and turn on accessibility options, all on this computer only.

In scope: the three parts below, small fixes in code they touch. Out: auto-update, anything sent to Slack, a macOS LaunchAgent.
No new dependency: Rune (pinned f3cee29) has `login_item`, `Tx::open_folder`, `Tx::announce`, `cx.reduced_motion`, `App::windowless`.
No agent, test, snap or demo registers a login item or touches real settings or Downloads. Casper is away: no questions, defaults below.

## Tasks

- [x] **A. Download folder**
  - Core `crates/core/src/media/folder.rs`: `DownloadFolder` (cheap clone, shared by every workspace's core): `new(default: Option<PathBuf>)`, `set_chosen(Option<PathBuf>)`, `available() -> bool`, `resolve() -> Resolved { dir: Option<PathBuf>, fell_back: bool }`. It replaces `MediaOptions.downloads_dir`. `resolve` runs off the UI thread at the start of each download: the chosen folder must be a directory in which a file can be created (a real attempt, removed again), else the default. Never creates the chosen folder.
  - A download that fell back shows a toast that names both folders. A chosen folder that fails is kept in the settings (a drive may come back) and tried again next time.
  - `open` and "Show in folder" (`media/download.rs`): a file saved in an earlier folder still opens. The stored path is only ever written by our downloader, so the check becomes: a regular file at the stored path. A missing file is forgotten as today.
  - `Settings.download_dir: Option<PathBuf>` (absolute only, else ignored), applied live to running cores and at launch.
  - Preferences > General: section "Downloads": the folder's path (home shortened to `~`, decided in core), "Change…" (Rune `open_folder`; cancel changes nothing), "Use Downloads" only when another folder is chosen. The folder is checked off the UI thread when the pane opens and after a pick, never at launch (macOS would ask for folder access). A bad folder shows a note: files are saved in the default folder instead.
  - Tests: core `tests/media/downloads.rs`: `a_download_goes_to_the_chosen_folder`, `a_change_applies_to_the_next_download`, `a_missing_chosen_folder_falls_back_and_says_so`, `a_read_only_chosen_folder_falls_back` (unix), `the_folder_is_used_again_when_it_is_back`; `open.rs`: `a_file_from_an_earlier_folder_still_opens`; settings round trip and a relative path is ignored; app `tests/prefs.rs`: picking, cancelling and going back to the default.
- [x] **B. Start at login**
  - Core `crates/core/src/login_start.rs`: `LoginState { Checking, On, Off, NeedsApproval, Unavailable(reason) }` and `login_row(&LoginState, busy, failed) -> LoginRow { on, enabled, note }`, tested.
  - App `crates/app/src/login.rs`: trait `LoginItems { status(), set(bool) -> Result<..> }`; the real one wraps `rune::login_item` with explicit `APP_ID`, `APP_NAME` and the background argument, built only in `main.rs` when `lifecycle::real_shell_allowed` and the build is installed: macOS exe inside `.app/Contents/MacOS/`, elsewhere not a debug build and not under a `target/` folder. Everything else gets an unavailable one with a reason. Nothing is stored in our settings: the system is the truth.
  - Preferences > General: switch "Start at login". Read off the UI thread when the pane opens and when the window gets focus with the pane open. During a change the switch is held; a failure flips back and says so in a note. NeedsApproval: off, with a note where to allow it, and on macOS a button that opens Login Items. An older answer never overwrites a newer one.
  - Background start: Windows and Linux entries carry `--background`. With it, the app starts through `App::windowless()` and marks its window closed; it opens the window when the tray setting is off, the tray does not come up, or nobody is signed in. macOS cannot pass arguments: a normal start with a window. If this needs over about 150 production lines or does not hold in Rune's code, leave it out and use a normal start.
  - Tests: core row states; app `tests/prefs.rs` with a fake: `the_switch_shows_the_system_state`, `a_failed_change_flips_back_and_says_so`, `a_removed_login_item_shows_after_focus`, `a_dev_build_draws_it_disabled`; unit tests for the installed check, for `--background` parsing and for the open-anyway decision.
- [x] **C. Accessibility pane** (`ui/prefs/accessibility.rs`, registered in `prefs.rs`)
  - `Settings.underline_links` (off): links to websites are always underlined wherever Slack text is drawn (messages, threads, attachments, topics, profiles), not mentions or our own text buttons. Mind row caches: a change shows at once.
  - `Settings.reduce_motion` (off): effective is system or own, joined only in `Motion::sync`, which also calls `cx.reduced_motion(true)`. While the system reduces motion the switch is drawn on and disabled, with a note.
  - `Settings.announce_messages` (on): core queues an announcement when a live message by someone else lands in the conversation or thread being looked at (the place that decides it needs no notification), text "Name: message" as plain text, shortened; several at once become the count. The app speaks them with `Tx::announce(.., Polite)`. History, edits, own messages and unfocused windows announce nothing. First check no live region already reads the list.
  - Tests: core announcement rules (open conversation, thread, own, other conversation, unfocused, several, shortened); app: `our_reduce_motion_switch_reaches_motion_and_rune`, `the_system_setting_wins`, `an_incoming_message_is_announced_once`, `the_switch_off_announces_nothing`, `underline_links_reaches_message_and_attachment_links`.
- [ ] **D. Close**: README, docs/motion.md, docs/live-testing.md, docs/review-later.md, plan deleted, land.

A and C may run in parallel only in separate worktrees; both touch `settings.rs`, so they run one after the other: A, B, C.
Files stay under 800 lines; no new top level file in `crates/app/tests`. `settings.rs` (739) moves its inline tests to `settings/tests.rs`.

UI check per task: each control has a visible effect, keyboard focus, a disabled state with a reason; notes appear and leave through `ui/switcher.rs` or instantly as other panes do; light and dark snaps of both panes.

## Defaults

- macOS starts with a window at login (its API passes no arguments).
- A chosen folder that is gone is kept, and used again when it is back.
- Announcements: on, only for the conversation or thread on screen.
- Reduce motion can add to the system setting, not switch it off.
- Underline covers links to websites only.

## Rulings after the plan review (these win over the text above)

A
- Rune's `native-file-dialog` feature is off, so today no file dialog opens at all, the upload one included (`ui/pending_files.rs:104` drops the error). First commit of A: turn the feature on, and show a toast when a dialog fails, there too. Report what it adds to Cargo.lock.
- `State` owns the `DownloadFolder` and gives clones to every core. Users to move: core media.rs, media/download.rs, sync/launch.rs, sync/mod.rs; app ui/state.rs, ui/mod.rs, ui/workspaces.rs; tests later/files.rs, search_tabs.rs.
- `resolve()` runs in `spawn_blocking` before the write, not under the model lock. The toast shows once the file is saved. Both folders bad: Failed, as today. `available()`: either folder is set. Demo and headless keep no folder.
- `open`: an absolute path to a regular file, not a link. Replaces the test `a_stored_path_outside_the_downloads_folder_is_never_opened` by one where a relative path, a link and a folder are refused. A file whose parent folder is gone too keeps its row (a drive may come back).
- A folder whose name is not UTF-8 is refused with a note.
- One shared "a pane was shown" hook for `open_prefs_at` and the nav click (B uses it too). `switch_row` gets an optional action and a note (B and C use it).

B
- NotFound is Off and can be switched; Unsupported is Unavailable. Installed on macOS: in `.app/Contents/MacOS/`, but not under `target/`, `/Volumes/` or an AppTranslocation path ("Move the app to Applications first"). The approval note differs per system (System Settings, Task Manager).
- Background start, Windows and Linux only, ignored in demo and headless: in `init`, after `set_tray_sink`, call `window_closed()` and `tray_ready()` (Rune's `on_ready` waits for a window). Open the window at once with the tray off or no workspace, once when the session turns out signed out, and when the tray is not up after 30 s (reuse `grace_over`).

C
- Announcements: a pure core function, called in `realtime_messages.rs` after the `m.notified` check and before `should_notify`. Channel and broadcast messages: `m.seen` (`on_view.rs`). Thread only replies: `Thread::is` plus window focus. Muted and paused conversations announce too; messages only shown to you do not. No text: "Name sent a file", or nothing. Unknown author: "Someone". Drained in the wake-up, dropped when off.
- `cx.reduced_motion(true)` on every view run, never `false`. These tests go in `tests/search_menu_reduced.rs` (REDUCED is one per process).
- Underline every `Span::Link`, attachment author and title (not "View message"), and links in profile fields. No row cache exists.
- New app code goes in new files: intake.rs and state.rs are nearly full.

D: also docs/platforms.md.
