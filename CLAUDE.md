# rusty-slack

Unofficial native Slack client in Rust. macOS first, Windows and Linux later. Goal: fast, low memory, feature complete over time. Inspired by rusty-teams.

## Architecture

Cargo workspace under `crates/`:

| Crate | Package | Job |
|---|---|---|
| `crates/slack-api` | `slack-api` | Typed Slack web API client (session token + `d` cookie), later the realtime socket |
| `crates/store` | `slack-store` | SQLite cache (rusqlite, bundled). Disposable: a schema change may drop and refetch, all but the tables of `schema::KEPT` (what only this computer knows) |
| `crates/core` | `slack-core` | Sync, state, mrkdwn parsing, view data (rows ready to draw) and commands |
| `crates/auth` | `slack-auth` | Keychain session storage; `rusty-slack-signin` helper binary (wry web view) |
| `crates/camera` | `slack-camera` | Camera and microphone to a `.mov`, state machine over a replaceable backend |
| `crates/pdf` | `slack-pdf` | Draws PDF pages as pictures through PDFKit, in a child process; a stub outside macOS |
| `crates/app` | `rusty-slack` | Rune UI only: draws `slack-core` view data, sends commands |

Rules:
- Only `crates/app` depends on Rune. A test (`crates/app/tests/rules/ui_boundary.rs`) enforces it.
- No logic in `app`: anything that decides data (filtering, sorting, unread math, formatting) lives in `slack-core` with tests.
- Motion follows `docs/motion.md`: tokens only in `crates/app/src/ui/motion.rs`, swaps through `ui/switcher.rs`. A test (`crates/app/tests/rules/motion_rules.rs`) enforces it.
- Accessibility follows `docs/accessibility.md`: role and name, keyboard, ring, contrast, 24 pt, dialogs, Reduce Motion. Tests `scenes a11y::`, `system dialog_returns::`, `settings contrast::` and `rules motion_rules::` enforce it.
- A control without a working action renders disabled through the clickable wrapper (`None` action); never a clickable-looking control that does nothing.
- App tests run with `cargo nextest run`, never `cargo test`: they set process-wide state, so each needs its own process.
- A new app test file goes in `crates/app/tests/<area>/` with a `mod` line in its `main.rs`, never at the top level (each top level file is a program of about 170 MB; a test enforces it).
- Secrets (xoxc token, `d` cookie) live only in the Keychain and memory. Never logged, never written to SQLite or files.
- Tests never touch the network. HTTP is tested against a local mock server with recorded fixtures.
- Toolchain is pinned in `rust-toolchain.toml` (Rune needs 1.99.1). Rune is a git dependency pinned to a rev; bump it deliberately in its own commit.

Tests never wait with a fixed sleep: `settle` or a condition. `scripts/gate slow [ms]` finds the ones that depend on speed ([slow run](docs/platforms.md#slow-run)).

Run: `scripts/run` builds the app and the sign-in helper and starts the app. `scripts/run --demo` runs on generated data with no account. Headless capture: `scripts/run --demo --snap <file.png>`, with `--theme light|dark` to pick the appearance. A conversation in its own window: `RUSTY_SLACK_DEMO_WINDOW=<channel id> scripts/run --demo --snap <file.png> --window conversation-1 --realtime --at 3`: Rune settles the main window only, so it needs the real seconds. Agents run headless only: `scripts/run` refuses a window under Claude Code (`CLAUDECODE` set). `RUSTY_SLACK_DEMO_LIVE` controls simulated realtime events in demo: on unless `0`; `--snap` defaults it to off and `scripts/gate` sets it off. `--demo` equals `RUSTY_SLACK_DEMO=1`. `RUSTY_SLACK_DEMO_TRAY=1` gives a demo in a window the real tray icon (`scripts/desktop-check`). `RUSTY_SLACK_DEMO_CHANNELS=<n>` adds n channels to the demo's channel browser. `RUSTY_SLACK_DEMO_SIZE=joined=n,users=n,unread=n,emoji=n` makes the demo that large and adds four channels with hard messages. `RUSTY_SLACK_DEMO_DEVICES=1` gives a demo in a window the real microphone; otherwise the demo records from a fake one, as every headless run and every run under Claude Code does (`crates/app/src/microphone.rs`). `scripts/run --snap` appends `--settle`. Any Rune tooling flag (`--snap`, `--inspect-socket`, `--window-script`, ...) or `RUNE_INSPECT_*` variable without demo exits 2 before the Keychain or a window (`crates/app/src/startup.rs`). The one thing before that in `main` is `slack_core::pdf_child_entry()`: started with `--rusty-slack-pdf-child <file>` the app only draws that PDF for the app that started it. A test that draws a real PDF names the child first (`set_child_program`). Release builds have no Rune tooling: a release snap needs `cargo build --release -p rusty-slack --features snap`; without it a tooling flag exits 2 naming the feature. Live tests on Casper's real session go only through the installed `slack-live` tool (redacted reads, writes in his self-DM only; it supersedes `slack-probe`): read docs/live-testing.md first, and never rebuild it casually (a rebuild costs Casper a Keychain prompt). Agents never read or copy files in the app's data dir (`~/Library/Application Support/rusty-slack`: caches, media, `sessions.json`, `slack-live/`) apart from running the installed `bin/slack-live`; tests use temp dirs.

## Workflow contract

- Stage: mvp
- Tracker: GitHub issues on CasperVerswijvelt/rusty-slack; read with `gh issue view <n> --comments`
- Host CLI: gh
- Fast gate: `scripts/gate fast`
- Full gate: `scripts/gate full`
- CI covers Linux and Windows. macOS is gated by `scripts/gate full` on Casper's Mac before each landing, also for outside PRs: read their diff first, since building runs their build scripts and tests on that Mac.
- Gate hooks: pre-commit runs `scripts/gate fast`; installed by `scripts/install-hooks`
- Base branch: main
- Merge policy: no PRs during the MVP. After the review passes (A- or better) the agent merges the phase branch into main and pushes main
- Landing: rebase on main, `scripts/gate full`, fast-forward main, push main
- Changelog: none
- Preview: `scripts/run` (real account) or `scripts/run --demo`
- Pair tool: `scripts/run --demo --snap <out.png>`, output in the scratchpad
- Decisions log: docs/decisions.md
- Follow-ups: GitHub issues via `gh issue create`, one each, linked from the PR body
- Review pitfalls: Rune imported outside `crates/app`; logic in `app` instead of `slack-core`; a token or cookie in a log, error message, panic, test fixture or SQLite; a test that hits the network; an unpinned git dependency
- Lasting choices: use of Slack web-only API methods and the realtime gateway; session and Keychain format
- Casper's live check happens once per phase, at phase close. Agents verify fix rounds and everything else themselves (tests, demo snaps, scripted reference checks, logs, and the session probe within its granted terms); never ask Casper to re-check a fix.
- The README's features and "What is missing" list are updated in each phase's close step, so it always matches main.
