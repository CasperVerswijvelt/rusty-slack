# Platforms

macOS is the platform the app is built and checked on. CI (`.github/workflows/ci.yml`) builds and tests on Windows and Linux with `scripts/gate full`, on push to main, pull requests and workflow_dispatch. macOS runs in CI only by manual switch (`-f macos=true`); `scripts/gate full` on a Mac gates it. Linux was run by hand once, in an Ubuntu 26.04 arm64 VM (see "Linux run"). Windows was run by hand once, in a Windows 11 arm64 VM (see "Windows run"). The release workflow also smoke-runs the AppImage on `ubuntu-22.04` (demo data, Xvfb).

Status words:
- verified: run and checked on that platform.
- type-checked: `cargo check` for that target passes on a Mac (no link, no run).
- built on CI: compiled, linted and its tests run on a GitHub-hosted runner (`windows-latest`, `ubuntu-latest`); the app itself never ran there.
- unverified: never run there.
- verified (VM): run in the Linux or Windows VM described under "Linux run" and "Windows run", demo data only.

| Feature | macOS | Windows | Linux |
|---|---|---|---|
| Session store (`KeychainStore`) | verified: Keychain (keyring `apple-native`) | verified (VM): `platform_store_round_trip` passes against Credential Manager (keyring `windows-native`), no entry left behind | verified (VM): `platform_store_round_trip` passes against gnome-keyring with a login keyring; Secret Service over D-Bus (keyring `sync-secret-service`, `crypto-rust`). With no Secret Service, or a daemon without a default keyring, saving fails and the sign-in screen shows "No keyring found. Install and unlock GNOME Keyring or KWallet." (#81; not tried on Linux) |
| Sign-in helper (`rusty-slack-signin`, wry and tao) | verified: WKWebView, non-persistent store | verified (VM; clippy with `--features signin` on CI): WebView2 InPrivate opens and loads Slack's sign-in page (not signed in); closing the window exits 1 | verified (VM; clippy with `--features signin` on CI): the web view opens on X11 and on Wayland and loads Slack's sign-in page (not signed in); closing the window exits 1; the app starts it from an unpacked archive |
| Notifications (`rune-notify`) | verified | verified (VM): a demo message while the window was minimised showed a toast, once the app registers its AppUserModelID (then `be.verswijvelt.rusty-slack`); before that Windows showed nothing | verified (VM): a demo message while the window was minimised sent `org.freedesktop.Notifications.Notify` and dunst drew it. verified on Plasma (Wayland): the app's name, and the icon of `packaging/linux/rusty-slack.desktop` where it is installed |
| Close keeps running, tray icon, app icon badge | built as the README describes and covered by tests, unverified on a real Mac (not checked in a real window): `keep_running` with `release_gpu_when_closed`, the Dock icon or a notification reopens the window, the Dock badge (`rune::taskbar::set_badge`) counts mentions, unread DMs and due Later reminders over all workspaces; the menu bar icon (`rune::tray`, template image, count as title) has Open, Pause notifications, Update your status... and Quit; tests use a recording badge and tray | type-checked only: the notification-area icon (`rune::tray`, the same coloured icons) is what keeps it running; closing quits while it is down or turned off (`lifecycle::TRAY`), and a host still gone after 5 seconds reopens a closed window; a second launch opens the running window (`single_instance`); the taskbar button badge is set through `WindowHandle::set_taskbar` | type-checked only: the status icon (`rune::tray`, StatusNotifierItem, the app icon with a blue dot for unreads and a pink one for mentions, DMs and due reminders) is what keeps it running; not run on a Linux desktop since it replaced the tray verified there; closing quits while it is down or turned off (`lifecycle::TRAY`), and a host still gone after 5 seconds reopens a closed window; a second launch opens the running window (`single_instance`); the launcher count goes through `WindowHandle::set_taskbar` (D-Bus LauncherEntry, GNOME/KDE docks), no dot |
| Window place and size at the next start | size and position kept in the settings; a saved place on no connected display is dropped (Rune), a size larger than the screen is brought inside; unverified in a real window | size, maximised and full screen only, not the position (Rune has no saved size call there); built on CI, never tried | X11 as on Windows. Not kept on Wayland: Rune reports no window placement there |
| Window icon | the bundle's | none set | app id verified on KWin (Wayland), X11 unverified: `rusty-slack` (Wayland `app_id`, X11 `WM_CLASS`), matching `packaging/linux/rusty-slack.desktop`; the embedded icon where no entry is installed |
| Clips (video and audio) | AVFoundation: decoding verified headless and with a windowless player (muted); sound and the window are unverified. `.webm`, `.mkv`, `.mka`, `.ogg`, `.oga`, `.ogv`, `.opus` and `.spx` show "Can't play this here" (Rune's `ogg-audio` feature is off) | built on CI: Media Foundation, never played there | built on CI, never played there: GStreamer 1.0, optional and loaded at run time; without it a clip shows "Can't play this here". It needs libgstreamer-1.0, libgstapp-1.0, libgstvideo-1.0 and the gst-plugins-base, gst-plugins-good, gst-plugins-bad and gst-libav plugins |
| Voice recording | built and tested with a fake microphone; the real microphone, the permission prompt and the signed build are unverified | not built: recording is macOS only for now. The record buttons are disabled ("Recording isn't available on this system yet") | not built, as on Windows |
| Video recording | built and tested with a fake camera; the real camera, the permission prompts, sound and the signed build are unverified. Off on real accounts (`VIDEO_CLIPS_AVAILABLE`), works in the demo | not built: `slack-camera` is a stub. The record buttons are disabled, as for voice | not built, as on Windows |
| Start at login | login item (System Settings, General, Login Items), starts with its window; unverified with a real login | `HKCU` `Run` key with `--background`; unverified with a real login | XDG autostart entry with `--background`, not in Flatpak; unverified with a real login |
| Company proxy and certificates (HTTP and realtime, `slack_api::Network`) | tested with a local proxy; the secure web proxy, else the SOCKS proxy, of the network in use, with its exceptions; authorities the user, admin and system trust settings trust for any TLS server. Real company network unverified | type-checked: the user's manual proxy with its exceptions (no `socks=`, no machine-wide policy); the user's Trusted Root store (it contains the machine's and group policy's) without what is in Untrusted | type-checked: environment variables only, desktop proxy settings are not read; the distribution's CA bundle (`SSL_CERT_FILE` counts) |
| Native file dialogs (upload, download folder) | built, tested with a fake dialog, never opened in a real window | built on CI, never opened there | built on CI, never opened there: needs an XDG desktop portal with a file chooser; without one the app says "Couldn't open the file dialog." |
| Downloads quarantine | verified: `com.apple.quarantine` xattr | none: no-op (no Mark of the Web) | none: no-op (Linux has no equivalent) |
| Open and show a downloaded file | `open` and `open -R`; tests use a recording opener, nothing launched in tests | verified (VM): Open launched the default app (Photos) and Show opened an Explorer window on the download folder. A raw `/select,"<path>"` with a space and a comma opens the right folder (#75); selection of the file was not captured | verified (VM): the buttons run `xdg-open <path>` and `xdg-open <folder>` and reach the registered handler; Show opens the folder, it does not select the file; with no handler nothing happens and nothing is shown |
| Window (X11 and Wayland) | verified | the app's bar is the title bar, with Rune's caption buttons on it (driven on a CI runner by `desktop-check`: move, resize, double click, the window menu, close). verified (VM): resize, maximise, restore and close (exit 0) work; the 732x540 minimum holds on edge drag. The first window is no larger than the screen and has the saved zoom's minimum, and a snap below the minimum grows back once (`desktop-check`, 1024x768); 150% scaling and real hardware are not tested (#128) | verified (VM): opens on X11 (Xvfb, openbox) and Wayland (weston); move, resize, the 732x540 minimum and close (exit 0) work. The app's bar is the title bar, with Rune's caption buttons in the desktop's button layout (driven under openbox on a CI runner; `RUNE_LINUX_FRAME=0` brings the system's bar back) |
| Input and shortcuts | verified: Cmd. Workspace 6 on the "French PC" layout is Cmd+Shift+6, since its 6 key types `-`, which zooms out, and workspace 1 on Czech is Cmd+Shift+1, since its 1 key types `+` | verified (VM): mouse, typing, send, channel switch, Jump to, a dialog and the image viewer work. Shortcuts use Ctrl (they were dead before the fix). Home, More and the rail views (DMs, Activity, Later, Files) are Alt+1, Alt+0 and Alt+2 to Alt+5, on the number row, which needs no Shift on French or Belgian AZERTY either; Ctrl+Shift with the same keys does it too (not tried on Windows), unless Shift types a symbol with its own shortcut: `=` on the German and Swiss 0 and `+` on the Swiss 1 zoom in, so there use Alt. Where the row types symbols without Shift, a symbol with a shortcut takes its key's workspace: workspace 6 on French AZERTY is Ctrl+Shift+6, since Ctrl+- zooms out, and workspace 1 on Czech has no key of its own, since Ctrl++ zooms in and Ctrl+Shift+1 is Home (#82, not tried on Windows) | verified (VM): mouse, typing, send, channel switch, Jump to, a dialog and the image viewer work on both. Shortcuts use Ctrl. Home, More and the rail views (DMs, Activity, Later, Files) are Alt+1, Alt+0 and Alt+2 to Alt+5, on the number row, which needs no Shift on French or Belgian AZERTY either; Ctrl+Shift with the same keys does it too (not tried on Linux), unless Shift types a symbol with its own shortcut: `=` on the German and Swiss 0 and `+` on the Swiss 1 zoom in, so there use Alt. Where the row types symbols without Shift, a symbol with a shortcut takes its key's workspace: workspace 6 on French AZERTY is Ctrl+Shift+6, since Ctrl+- zooms out, and workspace 1 on Czech has no key of its own, since Ctrl++ zooms in and Ctrl+Shift+1 is Home (#82, not tried on Linux) |
| Fonts, emoji, icons | verified | verified (VM) at 100%: Lato, icons and colour emoji draw. 150% scaling not tested (#128) | verified (VM): Lato and the icons are bundled and draw. Emoji need a system emoji font (`fonts-noto-color-emoji`), else boxes |
| Release archive (`scripts/package`) | verified: `.dmg` | verified (VM): the zip unpacks and both binaries start under x86_64 emulation; builds use the GUI subsystem, no console window (the beta had one) | built on CI: the `.AppImage` starts on `ubuntu-22.04` under Xvfb with lavapipe (`scripts/smoke-appimage`: direct, `--appimage-extract-and-run`, path with a space) in the release workflow. verified (VM): the tar.gz unpacks to a clean directory and starts there with both binaries; named `linux-arm64` on ARM. |
| UI tests (headless `Runtime`, Rune's CPU painter) | verified | built on CI, all pass | built on CI, all pass |
| GPU rendering (Rune) | verified | built on CI: the `--snap` render opened a device on `windows-latest` (probe run 50459572405) | built on CI: the `--snap` render opened a device on `ubuntu-latest` with Mesa lavapipe |
| Snaps (`scripts/run --demo --snap`) | verified locally and on CI (`macos-latest`) | built on CI: renders and the geometry check runs; "message row, with header" measures 54.50 against 53.12 with the runner fonts, so it has its own tolerance (`PLATFORM_TOLERANCE`) | built on CI: passes on `ubuntu-latest` |

Same session format everywhere: service `rusty-slack`, account = team id, secret = JSON `{token, d_cookie}`; team names and urls in `<data dir>/sessions.json`. Data dir: `~/Library/Application Support/rusty-slack` (macOS), `%APPDATA%\rusty-slack\data` (Windows), `~/.local/share/rusty-slack` (Linux).

With `--background` (Windows and Linux) the app starts without a window, behind the tray. The window opens when the tray icon is off, nobody is signed in, a saved session cannot be read (a locked keyring), or no tray icon came within 30 s.

Any other OS fails to build `slack-auth` on purpose: keyring would fall back to an in-memory mock and lose every session on exit.

## Proxy and certificates

`crates/slack-api/src/network.rs` decides both for every HTTP client, the realtime socket and `slack-live`.

- Order: `HTTPS_PROXY`, `ALL_PROXY` (either case), the system's setting, direct. `NO_PROXY` always counts, the system's exceptions only with the system's proxy. Loopback goes direct. Only https and wss use a proxy, through CONNECT or SOCKS, so it sees host and port and nothing of ours.
- Not supported: PAC scripts and automatic detection (WPAD), a sign-in other than a name and password in the proxy's address (no NTLM or Kerberos, no password from the Keychain), `<local>` and ports in Windows' exceptions.
- The system's exceptions match as the system does: `slack.com` is that host alone, `*.slack.com` its subdomains only. In `NO_PROXY` either means both.
- An `https://` proxy (TLS inside TLS) is tested too. `socks5://` and `socks4://` look names up here, `socks5h://` and `socks4a://` leave that to the proxy.
- A changed setting applies to connections made 5 s later or more. Open ones stay. The certificates are read once per run, on a background thread (110 to 175 ms for 157 on an M2 Pro); a new one needs a restart.
- The system's certificates come on top of the bundled Mozilla ones, if they are certificate authorities (basic constraints), so an old version 1 root without extensions is left out. When the store cannot be read, only the bundled ones count.
- macOS: a certificate counts when its settings trust it for TLS servers or for everything, not for one host, one app or another use only. The user's settings go before the admin's, those before the system's. One marked "Never Trust" is not trusted, also when it is bundled.
- Windows: [the user's store contains the machine's](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/local-machine-and-current-user-certificate-stores), [group policy's and the company directory's](https://learn.microsoft.com/en-us/windows/win32/seccrypto/system-store-locations). A certificate in Untrusted is not trusted, also when it is bundled. Microsoft's own list of revoked roots (a signed list, not certificates) is not read.
- Linux: `rustls-native-certs` finds the distribution's bundle. macOS and Windows are read in `network/roots.rs`, since that crate takes certificates trusted for something else as well.
- The sign-in helper sets no proxy in wry, so its web view goes by the system itself: WKWebView and WebView2 by the system settings, PAC included, WebKitGTK by the desktop's. Signing in can so work where the app then cannot connect.

## CI

CI runs `scripts/gate full` (fmt, clippy, the workspace tests, the demo snaps) on Linux and Windows, and on macOS only by manual switch. Linux and Windows, the slow ones, have two jobs each that run half the tests (`RUSTY_SLACK_TEST_PART`); the first also does fmt, clippy and the doctests, the second the snaps. macOS has one job. Windows leaves the accessibility audit (`a11y::audit_*`) to Linux and the Mac gate, apart from the notification preferences with their Windows-only switch (`ci-windows` in `.config/nextest.toml`). The tests run through cargo-nextest, which CI installs from a pinned, checksummed release: it runs the test binaries side by side, one process per test (`.config/nextest.toml`). The gate requires it. Run app tests with `cargo nextest run`, not `cargo test`: they set process-wide state (demo latency), so each test needs its own process. Linux installs GTK 3, WebKitGTK 4.1, libsoup 3, libdbus, xkbcommon, Wayland and the Vulkan loader with Mesa first. The demo snap step and its geometry check run on every OS. Hosted runners need no real GPU: Linux uses Mesa lavapipe, and all three OSes, macOS included, rendered in the probe (run 50459572405). On Windows the runner's fonts measure "message row, with header" at 54.50 against 53.12, so that check allows 1.58 px there and every other check 1.0 (`PLATFORM_TOLERANCE` in `scripts/check-snap`).

The check finds the composer box by its border colour (the same along the top and bottom edge, either theme) and takes the list bottom from it. The continuation pitch is the span over the count of the last author's lines (the "You" block: no header, no saved label), not a vote over all line pitches: on the Linux and Windows dark snaps code pills and mention chips moved some line tops by 3 to 4 px, and the vote then picked 34.00. The format strip is measured as well: icon pitch from the ink centres inside the groups 5, 3, 4, and strip height as twice the icon centre line below the box edge (the dark strip has the same fill as the input, so it has no edge). All six runner snaps pass both.

The audit above is the only test left out on Windows; none is on Linux. The UI tests draw with Rune's CPU painter and need no GPU or display, so there is no GPU skip switch; add one only when a test needs a real device.

Fixed for CI, both timing assumptions the Windows runner broke:
- `undecodable_image_keeps_the_placeholder` (`crates/app/tests/media/media.rs`) asserted the good avatar was not decoded yet; the runner had already decoded it.
- `draft_empty_text_deletes` (`crates/core/tests/sync/drafts.rs`) flushed during the first sync, and the flush gave up after its 1 s bound; it now waits for `Ready` first, like the other flush tests.

The trigger is push to main, pull requests and `workflow_dispatch` (`gh workflow run ci.yml --ref <branch>`).

### Slow run

`scripts/gate slow [ms]` runs the tests with a core that waits `ms` (300 by default) before each command and each publish, so a test that only passes on a fast machine fails. It is not part of the gate. Run it after changes to test support or to how core schedules work, on CI with the `slow_ms` input of a manual run. In a test:

- `settle`: wait until every core is idle and the window drew its view. The default.
- `settle_frames`: frames only, nothing new from core. For a state in between.
- `set_command_hold`: core handles no command until it is off. To act while an answer is out.
- `set_demo_hold`: demo calls wait out their latency until it is off. To look at a loading state.

A fixed sleep is not a wait. `crates/app/tests/rules/steady.rs` counts them in the app and core tests, and the blocking work and threads of core that `settle` cannot see. The counts are exact: lower a list when you remove one.

## Build from source on Linux

Tested on Ubuntu 26.04. Install these first (the same as in `.github/workflows/ci.yml`):

```sh
sudo apt install pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev libdbus-1-dev \
  libxkbcommon-dev libwayland-dev libvulkan1 mesa-vulkan-drivers
```

To run the app you also need `libxkbcommon-x11-0` (an X11 session fails to start without it), a Secret Service keyring such as GNOME Keyring, and an emoji font (`fonts-noto-color-emoji`; without one emoji draw as boxes). Shortcuts use Ctrl where macOS uses Cmd.

## Linux run

Done once on 2026-12-22 in an OrbStack Ubuntu 26.04 arm64 VM, demo data only, a private D-Bus session and an isolated XDG data dir. X11: Xvfb with openbox. Wayland: weston's x11 backend inside a second Xvfb, so the app was a real Wayland client; input came from `xdotool` on the outer display. Build: `cargo build --release` from a source copy, no GPU (Mesa software Vulkan). Packages beyond the build list above: `libxkbcommon-x11-0` (X11 fails to start without it, the error goes to stderr only), `fonts-noto-color-emoji`, `xdg-utils`, and for the checks `dunst`, `gnome-keyring`. Not checked: a real GPU, a desktop environment, KWallet, an x86_64 machine.

Fixed on the way: every Ctrl chord was ignored (Rune sets `cmd` and `ctrl` together off macOS), and tooltips drew the macOS symbols instead of Ctrl, Alt and Shift.

## Windows run

Done once on 2026-12-22 in a Windows 11 Pro arm64 VM (VMware Fusion, 1024x768, 100% scaling), demo data only, driven over ssh with scripts running in the logged-in console session. The published beta zip (x86_64, emulated) was checked first, then the branch build from CI artifacts (the VM has no clang, so `ring` cannot build there). `platform_store_round_trip` and the sign-in helper were built and run natively on arm64. Not checked: real hardware, a GPU, 150% scaling (#128), selecting the file in Explorer, an x86_64 machine.

Fixed on the way: every Ctrl chord was ignored (Rune sets `cmd` and `ctrl` together off macOS), release builds opened a console window (now the GUI subsystem), and notifications never showed (the app now registers an AppUserModelID).

A notification is taken back once its message is read, deleted or signed out of (`rune_notify::remove`); Linux only takes back what this run posted. Not tried on a real Windows or Linux machine.

## Windows notes

- Release builds have no console (GUI subsystem), so a startup error is invisible when you double-click. Rune prints a failed window or GPU start to stderr and exits 1 (`rune-host` `started`), and the app prints its own argument errors the same way (exit 2). To read them, start the exe from a shell with stderr redirected: `rusty-slack.exe 2> err.txt` in cmd, or `Start-Process .\rusty-slack.exe -RedirectStandardError err.txt` in PowerShell.
- Notifications need an AppUserModelID. On start the app writes the key `HKCU\Software\Classes\AppUserModelId\be.casperverswijvelt.rustyslack` (display name, no admin rights). Remove it with `reg delete "HKCU\Software\Classes\AppUserModelId\be.casperverswijvelt.rustyslack" /f`; the app writes it again on its next start. Builds up to 0.2.0-beta.3 used `be.verswijvelt.rusty-slack`; that key is left behind and can be deleted the same way. A failed write is printed to stderr (see above). The id is `APP_ID` in `crates/app/src/lib.rs`.

## Run by hand only

- `platform_store_round_trip` (`crates/auth/tests/platform_store.rs`): ignored, it writes to the real store. Run by hand on a machine with no session to lose. Passed on Linux (gnome-keyring) and on Windows (Credential Manager) in the VMs.
