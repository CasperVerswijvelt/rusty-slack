# Platforms

macOS is the platform the app is built and checked on. CI (`.github/workflows/ci.yml`) builds and tests on macOS, Windows and Linux with `scripts/gate full`, on push to main, pull requests and workflow_dispatch. Linux was run by hand once, in an Ubuntu 26.04 arm64 VM (see "Linux run"). The release workflow also smoke-runs the AppImage on `ubuntu-22.04` (demo data, Xvfb). Nobody has run the app on Windows yet.

Status words:
- verified: run and checked on that platform.
- type-checked: `cargo check` for that target passes on a Mac (no link, no run).
- built on CI: compiled, linted and its tests run on a GitHub-hosted runner (`windows-latest`, `ubuntu-latest`); the app itself never ran there.
- unverified: never run there.
- verified (VM): run in the Linux VM described under "Linux run", demo data only.

| Feature | macOS | Windows | Linux |
|---|---|---|---|
| Session store (`KeychainStore`) | verified: Keychain (keyring `apple-native`) | built on CI: Credential Manager (keyring `windows-native`); unverified at runtime | verified (VM): `platform_store_round_trip` passes against gnome-keyring with a login keyring; Secret Service over D-Bus (keyring `sync-secret-service`, `crypto-rust`). With no Secret Service, or a daemon without a default keyring, saving fails and the user sees only "Couldn't sign in. Try again." (#81) |
| Sign-in helper (`rusty-slack-signin`, wry and tao) | verified: WKWebView, non-persistent store | built on CI (clippy with `--features signin`): WebView2 InPrivate; unverified at runtime (needs the WebView2 runtime) | built on CI (clippy with `--features signin`): verified (VM): the web view opens on X11 and on Wayland and loads Slack's sign-in page (not signed in); closing the window exits 1; the app starts it from an unpacked archive |
| Notifications (`rune-notify`) | verified | built on CI, tests use a recording notifier; unverified at runtime | verified (VM): a demo message while the window was minimised sent `org.freedesktop.Notifications.Notify` and dunst drew it |
| Downloads quarantine | verified: `com.apple.quarantine` xattr | none: no-op (no Mark of the Web) | none: no-op (Linux has no equivalent) |
| Open and show a downloaded file | `open` and `open -R`; tests use a recording opener, nothing launched in tests | unverified: `explorer.exe <path>`, `explorer.exe /select,<path>` | verified (VM): the buttons run `xdg-open <path>` and `xdg-open <folder>` and reach the registered handler; Show opens the folder, it does not select the file; with no handler nothing happens and nothing is shown |
| Window (X11 and Wayland) | verified | unverified | verified (VM): opens on X11 (Xvfb, openbox) and Wayland (weston); move, resize, the 732x540 minimum and close (exit 0) work. The native title bar sits above the app's own bar (#79) |
| Input and shortcuts | verified: Cmd | unverified | verified (VM): mouse, typing, send, channel switch, Jump to, a dialog and the image viewer work on both. Shortcuts use Ctrl. Ctrl+1 and Ctrl+0 have no Home and More key (#82) |
| Fonts, emoji, icons | verified | unverified | verified (VM): Lato and the icons are bundled and draw. Emoji need a system emoji font (`fonts-noto-color-emoji`), else boxes |
| Release archive (`scripts/package`) | verified: `.dmg` | unverified | built on CI: the `.AppImage` starts on `ubuntu-22.04` under Xvfb with lavapipe (`scripts/smoke-appimage`: direct, `--appimage-extract-and-run`, path with a space) in the release workflow. verified (VM): the tar.gz unpacks to a clean directory and starts there with both binaries; named `linux-arm64` on ARM. The window class is `rune`, so the `.desktop` entry cannot match it (#80) |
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

## Linux run

Done once on 2026-12-22 in an OrbStack Ubuntu 26.04 arm64 VM, demo data only, a private D-Bus session and an isolated XDG data dir. X11: Xvfb with openbox. Wayland: weston's x11 backend inside a second Xvfb, so the app was a real Wayland client; input came from `xdotool` on the outer display. Build: `cargo build --release` from a source copy, no GPU (Mesa software Vulkan). Packages beyond the README's build list: `libxkbcommon-x11-0` (X11 fails to start without it, the error goes to stderr only), `fonts-noto-color-emoji`, `xdg-utils`, and for the checks `dunst`, `gnome-keyring`. Not checked: a real GPU, a desktop environment, KWallet, an x86_64 machine.

Fixed on the way: every Ctrl chord was ignored (Rune sets `cmd` and `ctrl` together off macOS), and tooltips drew the macOS symbols instead of Ctrl, Alt and Shift.

## Not run by anyone yet

- `platform_store_round_trip` (`crates/auth/tests/platform_store.rs`): ignored, it writes to the real store. Run by hand on a machine with no session to lose.
