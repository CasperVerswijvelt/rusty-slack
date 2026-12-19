# Platforms

macOS is the platform the app is built and checked on. Windows and Linux build from the same code; nothing has run there yet.

Status words:
- verified: run and checked on that platform.
- type-checked: `cargo check` for that target passes on a Mac (no link, no run).
- built on CI: compiled and tested on a CI runner (T2b fills this in).
- unverified: never run there.

| Feature | macOS | Windows | Linux |
|---|---|---|---|
| Session store (`KeychainStore`) | verified: Keychain (keyring `apple-native`) | type-checked: Credential Manager (keyring `windows-native`); unverified at runtime | type-checked: Secret Service over D-Bus (keyring `sync-secret-service`, `crypto-rust`); unverified at runtime, needs a running keyring daemon |
| Sign-in helper (`rusty-slack-signin`, wry and tao) | verified: WKWebView, non-persistent store | type-checked: WebView2 InPrivate; unverified (needs the WebView2 runtime) | type-checked: WebKitGTK in the window's GTK box (X11 and Wayland), ephemeral context; unverified |
| Notifications (`rune-notify`) | verified | type-checked; unverified | type-checked; unverified |
| Downloads quarantine | verified: `com.apple.quarantine` xattr | none: no-op (no Mark of the Web) | none: no-op (Linux has no equivalent) |
| GPU rendering (Rune) | verified | type-checked; unverified | type-checked; unverified |
| Snaps (`scripts/run --demo --snap`) | verified | unverified | unverified |

Same session format everywhere: service `rusty-slack`, account = team id, secret = JSON `{token, d_cookie}`; team names and urls in `<data dir>/sessions.json`. Data dir: `~/Library/Application Support/rusty-slack` (macOS), `%APPDATA%\rusty-slack\data` (Windows), `~/.local/share/rusty-slack` (Linux).

Any other OS fails to build `slack-auth` on purpose: keyring would fall back to an in-memory mock and lose every session on exit.

## How the cross-target checks ran

From a Mac with the `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu` std installed (`rustup target add`), `cargo check --all-targets` for every workspace crate, `slack-auth` also with `--features signin`. There is no cross C toolchain or Linux sysroot on the Mac, so the C parts (`ring`, bundled SQLite, `libdbus-sys`, the GTK and WebKitGTK sys crates) ran with a stub compiler and a stub `pkg-config` that create empty outputs. That checks every line of our Rust code for the target, but not the C builds or linking: those come from CI.

## Not run by anyone yet

- `platform_store_round_trip` (`crates/auth/tests/platform_store.rs`): ignored, it writes to the real store. Run by hand on a machine with no session to lose.
