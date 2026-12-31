# Plan: right on real Linux and Windows desktops (#128)

Deleted at close. Only what needs real hardware stays in the issue.

## Facts (Rune f3cee29, read from source)

- `App::titlebar(Titlebar::new(h).own_frame(true))` and `WindowSpec::titlebar` replace the native title bar on Windows and Linux. Rune draws the caption buttons in our band (Windows: 46 pt each, snap flyout; Linux: the desktop's button layout), and does move, resize edges, double click, Aero snap and the window menu (right click, Alt+Space). `Cx::chrome_insets()` gives `leading`, `trailing`, `height`. `Cx::titlebar_height` follows a zoom.
- Today the app sets no titlebar anywhere and reserves `NAV_X` (105 pt) on the left on every system.
- Minimum: `WM_GETMINMAXINFO` is answered, but Rune answers `WM_WINDOWPOSCHANGING` itself, so snap and `MoveWindow` go below. `WindowHandle::set_size_limits`, `Tx::resize_window` exist. No start clamp to the work area. `run_windows(|displays|)` gives `Display::work_area()` before a window exists. `on_placement` never fires on Wayland. `AppSpec.poll` has a `Tx` every frame.
- Session end: Windows runs `on_quit` from `WM_QUERYENDSESSION`. Linux: nothing handles SIGTERM or a lost display.
- Tray: closing hides only when `host_shown() == Some(true)`, else it quits. A host that goes away reopens the window after 5 s. Off in demo.
- Recording: Rune's `Recorder` already works on Windows (WASAPI, `.m4a` through Media Foundation, or WAV) and Linux (libpulse-simple or ALSA through dlopen, WAV or Opus/WebM, no AAC). The app gates it to macOS (`microphone.rs`, `state_launch.rs`). So no new dependency and few lines.

## Scope

In: the tasks below and small faults the pictures show. Out: a Rune fork or patch, video recording off macOS, real hardware checks, installers.

## Rules for small details

Decide yourself, take the smallest reversible default, log it in `docs/review-later.md` under "Linux and Windows desktops". macOS behaviour and pixels do not change.

## Rulings after the plan review

Paths: app, core = `crates/{app,core}/src`; R = the Rune checkout's `crates`.

Title bar (2):
- `Titlebar::new(TITLE_BAR_H).own_frame(true)` on Windows and Linux only: calling it on macOS changes the lights. `cx.titlebar_height(TITLE_BAR_H * zoom)` (window points); `chrome_insets()` is in view points already.
- The left space is decided by platform, not by the insets (macOS full screen has none and keeps `NAV_X`): a helper, `NAV_X` on macOS, `leading + CHROME_FRAME` elsewhere. Both uses: `app/ui/search.rs:573`, `search_menu.rs:269`. The field, the drag stretch and the open search panel keep clear of `trailing` too (the panel opens below the bar when it would reach under a control).
- Conversation window: both sides `max(leading, trailing, CHROME_FRAME)`, so the name stays centred. Sign-in and blank fill: a drag band pinned on top that moves nothing.
- `cx.caption_color(t.frame_text)` where our bar is drawn; the default over sign-in. Buttons stay lit over a scrim, and Windows does not drag while a dialog is open: accepted.
- Tests inject insets with `set_chrome_insets` (window points).

Size (3):
- Off macOS the app is built in a `rune::run_windows` factory (`WindowSpec::from_app("main", app)`): start size clamped to the work area over its scale, `min_size` from the saved zoom. No jump. Wayland's work area is the whole display.
- Windows only: a placement below the minimum (not maximised, full screen, minimised) grows once per undersized result, then `moved_onto_screen`. Not on Linux: a tiling window manager would fight it.
- A lost X or Wayland display is out of scope.

Quit (4):
- SIGTERM, SIGINT, SIGHUP (unless it was ignored) on Linux: tokio's `signal`, a small thread, `AppHandle::quit()` (runs `on_quit`, skips the question). A second signal ends the app at once. Also with the window closed to the tray.

Recording (6):
- Gate at `app/microphone.rs:21`; camera and video stay macOS only, also in the demo. Linux: `.wav` path and extension in `RealDevices::mic`. Permission always reads as granted; Windows refuses at open (`Fault::Denied`, the settings button works there). The card's "System Settings" and "This Mac" words get a version per system in core (`record/view.rs:112,137,140`). A missing device on Linux reads as "Couldn't start the microphone": accepted, in the docs. Check that `.wav` plays back.

Part 1 (tasks 1 to 3) landed on main at 308de57b.

Found by the first check, for 7:
- Windows: generic icon in the title bar and taskbar (only Linux sets one, no icon in the exe).
- Windows tray name holds the tooltip twice, with different counts: Windows 11 puts the icon's first tooltip (`NotifyIconSettings\InitialTooltip`, 6 mentions at launch) before the current one (4 after reading). Nothing of ours, no change.

## Tasks

- [x] **1. Desktop check.** `.github/workflows/desktop-check.yml`, `scripts/desktop-check/` (Linux shell + small Python, Windows PowerShell). On demand, and on pushes to `desktop-round` until close. `contents: read`, 45 min limit, demo data, no secrets. Drives a real window, takes pictures and an accessibility tree, uploads them. `RUSTY_SLACK_DEMO_TRAY=1` turns the tray on in a demo only. Accept: artifacts for X11, Wayland and Windows, with a pass/fail line per step.
- [x] **2. One title bar.** Windows and Linux use Rune's title bar with own frame, main and conversation windows, at `TITLE_BAR_H` times the zoom; the bar's content keeps clear of `leading` and `trailing`; sign-in and blank screens have a drag band. macOS is unchanged. Tests: the search field and history arrows stay clear of the insets at the minimum width and at 200%; no left space without leading controls. Accept: the pictures show one bar; move, resize, double click, right click, snap work in the check.
- [x] **3. Window size.** Start size clamped to the work area; saved zoom's minimum at launch on every system; a window put below its minimum by snap or a program grows back or stays usable. Pure size logic in `slack-core` with tests.
- [x] **4. Quit and session end.** Linux SIGTERM, SIGINT and SIGHUP run the same quit cleanup (drafts saved), without the quit question. Windows session end checked in the workflow. Close with a tray hides, without a tray quits, tray host lost reopens. Tests for the logic, workflow for the real thing.
- [ ] **5. 150% and Explorer.** Windows at 150% if the runner can be set to it, pictures; Show in Explorer selects a file whose name has spaces, a comma and non-Latin letters. 150% done. Not done: the selection. The runner opens the right folder and selects nothing, also through `SHOpenFolderAndSelectItems` (#128, needs a desktop Windows).
- [ ] **6. Voice recording on Windows and Linux.** Voice only, through Rune's `Recorder`: `.m4a` on Windows, `.wav` on Linux. Honest words per system for permission and a missing device. Tests with the fakes. Untested on real hardware, said so in the docs.
- [ ] **7. Whatever the pictures and trees show.** Listed here as found.

## Defaults and open questions

- Own frame on every Linux desktop, also KDE and X11, as Slack does · alt: the native bar there · cost: `RUNE_LINUX_FRAME=0` gives the native bar back.
- Linux records WAV (about 6 MB a minute) · alt: Opus/WebM needs libopus and a new file type in core.

## Landings

Two: tasks 1 to 3, then 4 to 7. Each reviewed, gated and with a branch CI run.
