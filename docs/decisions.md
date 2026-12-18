# Decisions

- 2026-12-18 · Sign in with the Slack web session (xoxc token + `d` cookie) captured from an embedded web view, not an official OAuth app · works in any workspace without admin approval and gives full features; accepted risk: unofficial, can break, may trip workspace security alerts
- 2026-12-18 · UI toolkit: Rune (anomalyco/rune), pinned git rev · modern GPU UI with web target, proven by opencode; revisit after the MVP
- 2026-12-18 · Only the `app` crate depends on Rune; all logic lives in toolkit-free crates · keeps a toolkit switch to a rewrite of `app` only
- 2026-12-18 · MVP scope: one workspace, channels and DMs with unreads, history, threads, send/edit/delete, reactions, mrkdwn, inline images, realtime, local cache, notifications, Cmd+K switcher
- 2026-12-18 · Public repo CasperVerswijvelt/rusty-slack, MIT licensed
- 2026-12-18 · Sign-in runs in a separate helper process (`rusty-slack-signin`, wry) that hands the session to the app over a pipe; only the app writes the Keychain · avoids mixing wry's and Rune's event loops
- 2026-12-18 · The SQLite cache is disposable: a schema change bumps a version and refetches, no data migrations · nothing in it is user-authored except drafts, which come later
- 2026-12-18 · Load the self user, team and conversation list with the web-only `client.userBoot` · one call gives what the web client starts with; undocumented, so fields are optional and unknown fields ignored
- 2026-12-18 · Load unread state and mention counts with the web-only `client.counts` · one call for every conversation; undocumented, same lenient parsing
- 2026-12-18 · Never call `users.list`; resolve users one by one with `users.info` and cache them · `users.list` with a session token can trigger logouts on Enterprise Grid
- 2026-12-18 · Session format: Keychain item with service `rusty-slack`, account = team id, secret = JSON `{token, d_cookie}`; team id, name and url (no secrets) in `<data dir>/sessions.json` (macOS `~/Library/Application Support/rusty-slack`), whose order is the session order · secrets stay in the Keychain, the list stays readable without a Keychain prompt
- 2026-12-18 · Match the official Slack desktop client's UI and behaviour; differ only in being native, fast and light · users should feel at home with no relearning
- 2026-12-18 · Phase 0 follows the system light/dark mode with Slack's default colours; custom themes come later · parity with Slack's defaults first
- 2026-12-18 · Sizes match Slack desktop at its default 100% zoom · Casper uses the default zoom
- 2026-12-18 · Motion follows docs/motion.md (Casper's motion rules, adapted to desktop) · subtle fades and size changes, one token module, enforced by a test
- 2026-12-18 · App display name "Rusty Slack"; icon is an original Slack-inspired mark, never Slack's logo · Slack's logo is a registered trademark
- 2026-12-18 · App icon: "Rust hash", an original rounded # of four rust-toned capsules (crates/app/assets/icon.svg)
- 2026-12-18 · Unbuilt controls show as disabled (dimmed, no hover, arrow cursor) until they work · visible at a glance what is clickable
