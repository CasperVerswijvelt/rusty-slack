<p align="center">
  <img src="crates/app/assets/icon.svg" width="96" height="96" alt="Rusty Slack icon">
</p>

<h1 align="center">Rusty Slack</h1>

<p align="center">A native Slack client in Rust that looks and behaves like Slack, without the browser engine.</p>

## Why it exists

The official Slack desktop app is a heavy Electron web page. Rusty Slack is a native client that looks and behaves like Slack but starts fast and uses little memory. Inspired by [rusty-teams](https://github.com/danieldaeschle/rusty-teams).

## Showcase

Demo data, no real account.

| Dark | Light |
|---|---|
| ![Channel, dark](docs/images/channel-dark.png) | ![Channel, light](docs/images/channel-light.png) |
| ![Thread, dark](docs/images/thread-dark.png) | ![Thread, light](docs/images/thread-light.png) |

## Features

- **Messaging:** channels and DMs, history that loads as you scroll, a sticky date chip you can open to jump to a day, live updates, send, edit and delete (Up in an empty composer edits your last message), threads, reactions with an emoji picker, mrkdwn formatting, drafts per channel and thread
- **Navigation:** a rail with Home, DMs, Activity (live badge) and Later, Unreads and Threads views, Starred, custom and Apps sidebar sections, a Create new menu on the rail, your own avatar with presence, Cmd+K search menu (jump to a conversation, complete filters, recent searches), back and forward buttons (Cmd+[ and Cmd+], or the mouse buttons) with a Recent list, search with Messages, Files, Channels and People tabs, modifiers for messages and files, and jumping to a result in context
- **Read state:** unread and mention badges, the "New" divider, mark read and unread, mark all read, shortcuts for each, steady across refreshes and reconnects
- **Media:** images, files, avatars and animated custom emoji; app messages show the bot's avatar and an APP badge
- **App message controls:** links work; apart from buttons on app messages only you can see, the other controls are drawn disabled
- **Image viewer:** click an inline image and it flies into a viewer panel; click, scroll, pinch or the slider zooms, drag pans, rotate, download and a menu (view thread, open, copy link); Esc closes and it flies back
- **Downloads:** save a file from its card, then Open it with the default app or show it in Finder; the downloaded state survives a restart
- **Awareness:** presence dots, typing indicators, system notifications
- **Workspaces:** sign in with your browser session, several workspaces at once
- **Look:** dark and light, theme presets in Preferences (Cmd+,), zoom
- **Files and links:** file upload with Cmd+O, drag and drop and paste, link previews you can hide, long URLs wrap and code blocks scroll sideways
- **People:** profiles and status with clear-after, status emoji next to names
- **Pins and bookmarks:** pin and unpin, the pinned list, the channel bookmarks bar with a More menu
- **Channel header:** star, topic, member faces and count (opens Members), bell, search in the channel, a menu, and Messages, Files and links, Pins and + tabs; the same for DMs
- **Sharing:** forward, copy link, quick reactions
- **Later:** Remind me; saved items and stars are reread to pick up changes from other Slack clients
- **Composing:** a rich text composer with a formatting toolbar (bold, italic, underline, strike, code, links, lists, quotes, code blocks), autocomplete for @ people and groups, # channels and : emoji, slash commands (built-ins, and any workspace command through Slack, with the app's preview and buttons when it answers with one, like /giphy), typed web addresses become links
- **Conversation details:** About, Members, Integrations and Settings tabs, with edits for name, topic, description and members
- **Notifications:** global and per-channel levels from a bell in the channel header, keywords highlighted, Pause notifications, a notification schedule, all synced with Slack's other clients
- **Accessibility:** VoiceOver labels and roles, F6 and Shift+F6 between sections, visible focus rings, Increase Contrast
- **In the background:** closing the window keeps the app running, with notifications, an unread count on the Dock icon and a tray icon (menu bar on macOS) that shows unread and mentions and pauses notifications; the Dock icon, the tray or a notification brings the window back, Quit quits; Preferences has a switch for the tray icon
- **Updates:** a notice when a newer release is published (install is manual)
- **Speed:** a local cache for an instant start
- **Platforms:** macOS. Windows (zip) and Linux (tar.gz and AppImage, with a tray icon) build and test on CI and were run by hand in a VM, demo data only (see [docs/platforms.md](docs/platforms.md)); neither has had a real Slack session.

## Coming

- Stars and saved items that follow other clients in real time: the live events are not confirmed yet (#29)
- Pressing buttons and menus on app messages in channels (pressing buttons works only for app messages only you can see)
- Scheduling (#70)
- Auto-update (#59)
- Huddles
- Canvases and lists
- Windows and Linux with a real Slack session, on real hardware

## Tech stack

| | Rusty Slack | Slack desktop |
|---|---|---|
| UI | Rust with [Rune](https://github.com/anomalyco/rune), GPU drawn in a native window | Web app in Electron |
| Runtime | One native binary | Bundled Chromium plus Node.js |
| Storage | SQLite cache, session in the Keychain | Browser storage |
| App size on disk | 46 MB app (both binaries, release bundle) | 312 MB (`Slack.app`) |
| Memory | 180 MB peak at start, 181 MB after 20 channel opens (demo data, headless) | 674 MB across 7 processes, normal use |
| Startup | 112 ms to first frame (headless demo, no cache) | Loads the web app |

Measured on one Mac. Sizes come from `du -sh` and a release build. Slack's memory is the summed RSS of its running processes (`ps -axo rss,comm`). Ours is the peak RSS (`/usr/bin/time -l`) of a headless demo snapshot run, so it covers startup and one drawn frame, not a long session. Our numbers are from a release build on an Apple M3 with 24 GB, demo data, headless, median of 3: peak RSS at start with one frame (179.7 MB with `--settle`, against 148 MB measured earlier by the same method) and after 20 channel opens (181.0 MB), and time to first frame with no cache (111.5 ms). Start from a filled cache (`crates/app/examples/first_frame.rs`, same Mac, median of 5) takes 52 ms to the first frame with the sidebar rows, of which 4 ms loads the cache. The cache is invented: 200 channels, 80 DMs, 20 group DMs, 3,000 users and 100,000 messages in 26 MB, just written, so the disk cache is warm. That frame has no messages yet: the open conversation is read only after the session comes from the Keychain, and neither the Keychain nor a real account's cache is part of the measurement. The two memory numbers are not like for like.

## Status

An early MVP, macOS first. Phases 0 to 10 are done. It signs in with Slack's web client session, which is unofficial, can break, and may trigger security alerts in your workspace. The token stays in the macOS Keychain. Not affiliated with Slack.

## Install

Download the DMG from a release (none published yet), or build it with `scripts/package` (about 23 MB DMG, 46 MB app). Unsigned builds need the Gatekeeper step on the first open, see [docs/release.md](docs/release.md). The Windows and Linux archives were started in a VM (details in [docs/platforms.md](docs/platforms.md)). Each release also carries `RustySlack-<version>-linux-x86_64.AppImage` next to the Linux tar.gz; it needs the host's WebKitGTK 4.1 for sign-in, see [docs/release.md](docs/release.md).

## Build and run

The Rust toolchain is pinned in `rust-toolchain.toml`.

```sh
scripts/run          # build and start with your account
scripts/run --demo   # generated data, no account
```

On Linux (tested on Ubuntu 26.04), install these system packages first (same as in `.github/workflows/ci.yml`):

```sh
sudo apt install pkg-config libgtk-3-dev libwebkit2gtk-4.1-dev libsoup-3.0-dev libdbus-1-dev \
  libxkbcommon-dev libwayland-dev libvulkan1 mesa-vulkan-drivers
```

To run it you also need `libxkbcommon-x11-0` (an X11 session fails to start without it), a Secret Service keyring such as GNOME Keyring, and an emoji font (`fonts-noto-color-emoji`; without one emoji draw as boxes). Shortcuts use Ctrl where macOS uses Cmd. Home and More are Alt+1 and Alt+0 (Ctrl+1 and Ctrl+0 on macOS).

## Layout

- `crates/slack-api`: typed Slack web API client and realtime socket
- `crates/store`: SQLite cache
- `crates/core`: sync, state, mrkdwn, view data and commands
- `crates/auth`: Keychain session storage and the sign-in helper
- `crates/app`: the Rune UI

## License

MIT
