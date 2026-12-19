# Platforms

macOS is the platform the app is built and checked on. CI (`.github/workflows/ci.yml`) builds and tests every push to main on macOS, Windows and Linux with `scripts/gate full`. Nobody has run the app on Windows or Linux yet.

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
| Downloads quarantine | verified: `com.apple.quarantine` xattr | none: no-op (no Mark of the Web) | none: no-op (Linux has no equivalent) |
| UI tests (headless `Runtime`, Rune's CPU painter) | verified | built on CI, all pass | built on CI, all pass |
| GPU rendering (Rune) | verified | unverified: no window or GPU device opened on CI | unverified: no window or GPU device opened on CI |
| Snaps (`scripts/run --demo --snap`) | verified locally; skipped on CI (`RUSTY_SLACK_SKIP_SNAP=1`) | unverified: skipped on CI | unverified: skipped on CI |

Same session format everywhere: service `rusty-slack`, account = team id, secret = JSON `{token, d_cookie}`; team names and urls in `<data dir>/sessions.json`. Data dir: `~/Library/Application Support/rusty-slack` (macOS), `%APPDATA%\rusty-slack\data` (Windows), `~/.local/share/rusty-slack` (Linux).

Any other OS fails to build `slack-auth` on purpose: keyring would fall back to an in-memory mock and lose every session on exit.

## CI

One job per OS runs `scripts/gate full` (fmt, clippy, `cargo test --workspace`). Linux installs GTK 3, WebKitGTK 4.1, libsoup 3, libdbus, xkbcommon, Wayland and the Vulkan loader with Mesa first. The demo snap step is skipped everywhere (`RUSTY_SLACK_SKIP_SNAP=1`): a GitHub-hosted runner may not give Rune a GPU device.

No test is skipped on Windows or Linux. The UI tests draw with Rune's CPU painter and need no GPU or display, so there is no GPU skip switch; add one only when a test needs a real device.

Fixed for CI, both timing assumptions the Windows runner broke:
- `undecodable_image_keeps_the_placeholder` (`crates/app/tests/media.rs`) asserted the good avatar was not decoded yet; the runner had already decoded it.
- `draft_empty_text_deletes` (`crates/core/tests/sync.rs`) flushed during the first sync, and the flush gave up after its 1 s bound; it now waits for `Ready` first, like the other flush tests.

The trigger is push to main, pull requests and `workflow_dispatch` (`gh workflow run ci.yml --ref <branch>`).

## How the cross-target checks ran before CI

From a Mac with the `x86_64-pc-windows-msvc` and `x86_64-unknown-linux-gnu` std installed (`rustup target add`), `cargo check --all-targets` for every workspace crate, `slack-auth` also with `--features signin`. There is no cross C toolchain or Linux sysroot on the Mac, so the C parts (`ring`, bundled SQLite, `libdbus-sys`, the GTK and WebKitGTK sys crates) ran with a stub compiler and a stub `pkg-config` that create empty outputs. That checks every line of our Rust code for the target, but not the C builds or linking: those come from CI.

## Not run by anyone yet

- `platform_store_round_trip` (`crates/auth/tests/platform_store.rs`): ignored, it writes to the real store. Run by hand on a machine with no session to lose.
