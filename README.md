# <img src="crates/app/assets/icon.svg" width="40" align="center" alt=""> Rusty Slack

A native Slack client in Rust that looks and behaves like Slack, without the browser engine.

## Why it exists

The official Slack desktop app is a heavy Electron web page. Rusty Slack is a native client that looks and behaves like Slack but starts fast and uses little memory. Inspired by [rusty-teams](https://github.com/danieldaeschle/rusty-teams).

## Showcase

Demo data, no real account.

| Dark | Light |
|---|---|
| ![Channel, dark](docs/images/channel-dark.png) | ![Channel, light](docs/images/channel-light.png) |
| ![Thread, dark](docs/images/thread-dark.png) | ![Thread, light](docs/images/thread-light.png) |

## Features

- Sign in with your browser session
- Channels and DMs with unreads and mention badges
- History, with older pages loading as you scroll up
- Live updates
- Send, edit and delete
- Threads
- Reactions and an emoji picker
- Mark read, with the "New" divider
- mrkdwn formatting
- Dark and light, plus theme presets in Preferences (Cmd+,)
- A local cache for an instant start
- Search with modifiers, and jump to a result in context
- Multiple workspaces
- Presence dots and typing indicators
- Images, files, avatars and animated custom emoji
- System notifications
- Cmd+K quick switcher
- Drafts kept per channel and thread
- Zoom
- Windows and Linux builds (CI only, not yet run by hand)

## Tech stack

| | Rusty Slack | Slack desktop |
|---|---|---|
| UI | Rust with [Rune](https://github.com/anomalyco/rune), GPU drawn in a native window | Web app in Electron |
| Runtime | One native binary | Bundled Chromium plus Node.js |
| Storage | SQLite cache, session in the Keychain | Browser storage |
| App size on disk | 58 MB binary plus 1.7 MB sign-in helper | 312 MB (`Slack.app`) |
| Memory | 148 MB peak, demo data, one frame | 674 MB across 7 processes, normal use |
| Startup | Window and first frame from the local cache, no page to load | Loads the web app |

Measured on one Mac. Sizes come from `du -sh` and a release build. Slack's memory is the summed RSS of its running processes (`ps -axo rss,comm`). Ours is the peak RSS (`/usr/bin/time -l`) of a headless demo snapshot run, so it covers startup and one drawn frame, not a long session. The two memory numbers are not like for like.

## Status

An early MVP, macOS first. It signs in with Slack's web client session, which is unofficial, can break, and may trigger security alerts in your workspace. The token stays in the macOS Keychain. Not affiliated with Slack.

## Build and run

The Rust toolchain is pinned in `rust-toolchain.toml`.

```sh
scripts/run          # build and start with your account
scripts/run --demo   # generated data, no account
```

## Layout

- `crates/slack-api`: typed Slack web API client and realtime socket
- `crates/store`: SQLite cache
- `crates/core`: sync, state, mrkdwn, view data and commands
- `crates/auth`: Keychain session storage and the sign-in helper
- `crates/app`: the Rune UI

## License

MIT
