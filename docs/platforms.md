# Platforms

macOS is the platform the app is built and checked on. CI (`.github/workflows/ci.yml`) builds and tests on macOS, Windows and Linux with `scripts/gate full`, on push to main, pull requests and workflow_dispatch. Nobody has run the app on Windows or Linux yet.

Status words:
- verified: run and checked on that platform.
- type-checked: `cargo check` for that target passes on a Mac (no link, no run).
- built on CI: compiled, linted and its tests run on a GitHub-hosted runner (`windows-latest`, `ubuntu-latest`); the app itself never ran there.
- unverified: never run there.

| Feature | macOS | Windows | Linux |
|---|---|---|---|
| Session store (`KeychainStore`) | verified: Keychain (keyring `apple-native`) | built on CI: Credential Manager (keyring `windows-native`); unverified at runtime | built on CI: Secret Service over D-Bus (keyring `sync-secret-service`, `crypto-rust`); unverified at runtime, needs a running keyring daemon |
| Sign-in helper (`rusty-slack-signin`, wry and tao) | verified: WKWebView, non-persistent store | built on CI (clippy with `--features signin`): WebView2 InPrivate; unverified at runtime (needs the WebView2 runtime) | built on CI (clippy with `--features signin`): WebKitGTK in the window's GTK box (X11 and Wayland), ephemeral context; unverified at runtime |
| Notifications (`rune-notify`) | verified | built on CI, tests use a recording notifier; unverified at runtime | built on CI, tests use a recording notifier; unverified at runtime |
| Close keeps running, tray icon, app icon badge | unverified on a real Mac: `keep_running` with `release_gpu_when_closed`, the Dock icon or a notification reopens the window, the Dock badge (`rune::taskbar::set_badge`) counts mentions plus unread DMs over all workspaces; the menu bar icon (`rune::tray`, template image, count as title) has Open, Pause notifications and Quit; tests use a recording badge and tray | type-checked only: the notification-area icon (`rune::tray`) is what keeps it running; closing quits while it is down or turned off (`lifecycle::TRAY`); a second launch opens the running window (`single_instance`); the taskbar button badge is set through `WindowHandle::set_taskbar` | type-checked only: the status icon (`rune::tray`, StatusNotifierItem) is what keeps it running; closing quits while it is down or turned off (`lifecycle::TRAY`); a second launch opens the running window (`single_instance`); the launcher count goes through `WindowHandle::set_taskbar` (D-Bus LauncherEntry, GNOME/KDE docks), no dot |
| Downloads quarantine | verified: `com.apple.quarantine` xattr | none: no-op (no Mark of the Web) | none: no-op (Linux has no equivalent) |
| Open and show a downloaded file | `open` and `open -R`; tests use a recording opener, nothing launched in tests | unverified: `explorer.exe <path>`, `explorer.exe /select,<path>` | unverified: `xdg-open <path>`, `xdg-open <folder>` |
| UI tests (headless `Runtime`, Rune's CPU painter) | verified | built on CI, all pass | built on CI, all pass |
| GPU rendering (Rune) | verified | built on CI: the `--snap` render opened a device on `windows-latest` (probe run 50459572405) | built on CI: the `--snap` render opened a device on `ubuntu-latest` with Mesa lavapipe |
| Snaps (`scripts/run --demo --snap`) | verified locally and on CI (`macos-latest`) | built on CI: renders and the geometry check runs; "message row, with header" measures 54.50 against 53.12 with the runner fonts, so it has its own tolerance (`PLATFORM_TOLERANCE`) | built on CI: passes on `ubuntu-latest` |

Same session format everywhere: service `rusty-slack`, account = team id, secret = JSON `{token, d_cookie}`; team names and urls in `<data dir>/sessions.json`. Data dir: `~/Library/Application Support/rusty-slack` (macOS), `%APPDATA%\rusty-slack\data` (Windows), `~/.local/share/rusty-slack` (Linux).

Any other OS fails to build `slack-auth` on purpose: keyring would fall back to an in-memory mock and lose every session on exit.

## CI

One job per OS runs `scripts/gate full` (fmt, clippy, `cargo test --workspace`). Linux installs GTK 3, WebKitGTK 4.1, libsoup 3, libdbus, xkbcommon, Wayland and the Vulkan loader with Mesa first. The demo snap step and its geometry check run on all three. Hosted runners need no real GPU: Linux uses Mesa lavapipe, and all three OSes rendered in the probe (run 50459572405). On Windows the runner's fonts measure "message row, with header" at 54.50 against 53.12, so that check allows 1.58 px there and every other check 1.0 (`PLATFORM_TOLERANCE` in `scripts/check-snap`).

The check finds the composer box by its border colour (the same along the top and bottom edge, either theme) and takes the list bottom from it. The continuation pitch is the span over the count of the last author's lines (the "You" block: no header, no saved label), not a vote over all line pitches: on the Linux and Windows dark snaps code pills and mention chips moved some line tops by 3 to 4 px, and the vote then picked 34.00. The format strip is measured as well: icon pitch from the ink centres inside the groups 5, 3, 4, and strip height as twice the icon centre line below the box edge (the dark strip has the same fill as the input, so it has no edge). All six runner snaps pass both.

No test is skipped on Windows or Linux. The UI tests draw with Rune's CPU painter and need no GPU or display, so there is no GPU skip switch; add one only when a test needs a real device.

Fixed for CI, both timing assumptions the Windows runner broke:
- `undecodable_image_keeps_the_placeholder` (`crates/app/tests/media.rs`) asserted the good avatar was not decoded yet; the runner had already decoded it.
- `draft_empty_text_deletes` (`crates/core/tests/sync/drafts.rs`) flushed during the first sync, and the flush gave up after its 1 s bound; it now waits for `Ready` first, like the other flush tests.

The trigger is push to main, pull requests and `workflow_dispatch` (`gh workflow run ci.yml --ref <branch>`).

## Not run by anyone yet

- `platform_store_round_trip` (`crates/auth/tests/platform_store.rs`): ignored, it writes to the real store. Run by hand on a machine with no session to lose.
