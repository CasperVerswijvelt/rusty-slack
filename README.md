<p align="center">
  <img src="crates/app/assets/icon.svg" width="96" height="96" alt="">
</p>

<h1 align="center">Rusty Slack</h1>

<p align="center">An unofficial Slack desktop client written in Rust, without a browser engine.</p>

<p align="center">
  <a href="https://github.com/CasperVerswijvelt/rusty-slack/releases"><img src="https://img.shields.io/github/v/release/CasperVerswijvelt/rusty-slack?include_prereleases&label=release" alt="Latest release"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/main-dark.png">
    <img src="docs/images/main-light.png" width="900" alt="A channel with a thread open beside it (demo data)">
  </picture>
</p>

## Install

Downloads are on the [releases page](https://github.com/CasperVerswijvelt/rusty-slack/releases). The builds are betas. From 0.2.0-beta.4 the macOS app is signed and notarized. The Windows build is not signed.

- **macOS (Apple silicon):** open the DMG and drag Rusty Slack to Applications. Coming from an older beta, read [the upgrade steps](docs/release.md#install).
- **Windows (x86_64):** unzip and run `rusty-slack.exe`. SmartScreen may warn. It needs the WebView2 runtime, which current Windows includes.
- **Linux (x86_64):** unpack the tar.gz and run `rusty-slack`, or make the AppImage executable and run it. Both need [some system libraries](docs/release.md#linux-host-needs). Playing clips also needs GStreamer (optional).

More detail is in [docs/release.md](docs/release.md) and [docs/platforms.md](docs/platforms.md).

## Features

### Messages and threads

Channels and direct messages update live, with threads (a bar under a message pictures who replied and says when last, and a reply also sent to the channel quotes the message it answers and opens its thread), reactions, mentions and custom emoji. A `/me` message reads in italics as what its sender does. Messages show quotes, underlined and struck text, and dates in your own time zone and clock. Tables show as tables, with the first ten rows and the rest on request, and a wide one scrolls sideways. Apps' and AI answers written in Markdown show formatted, with lists, task lists, headers, code and tables. The composer has a formatting toolbar, autocomplete, slash commands (also to open search, the channel browser, views and dialogs, to message someone, and to archive, rename, describe or remove from a channel) and the system's spell check (Preferences turns it off and, on Windows and Linux, picks its languages), and keeps a draft per channel and thread, over a restart too, with its chosen GIFs and attached files. Undo in the empty box, within 15 seconds of sending, takes the message back and returns its text. A typed `:)` becomes its emoji, which one undo takes back and Preferences turns off. `- `, `* ` or `1. ` typed at the start of a line starts a list, which one undo takes back. `+:tada:` sent alone reacts to the latest message. A very long paste can be sent as a text snippet instead. An edit you navigate away from is kept until you save or cancel it, over a restart too. A channel you are reading without being in it has a Join button in place of the message box. It asks before `@channel`, `@everyone` or `@here` goes to a channel with six or more people. You can edit, delete, forward, pin and save messages, or ask to be reminded of one. Right-click opens a message's menu. A mention opens the person or the channel, and a Slack message link of a signed-in workspace opens in the app. Hovering a reaction says who reacted. People joining and leaving one after another read as one line, with every name in its tooltip, which also opens while the line has keyboard focus. Hovering a time gives the full date, and a message grouped under another shows its time on hover. When the first unread message is above what you see, a bar says how many are new and since when, goes there on a click and marks the conversation as read. While you read older messages, a button above the message box counts what came in below, or says "Latest messages", and takes you there, also from a window jumped into history. End on a focused message does the same there.

The Threads view lists the threads you follow, unread first. Its messages have the same actions as anywhere else, and clips play in place. "Reply..." under a thread opens the message box right there, with its draft, files, mentions and "Also send to", so you can answer without leaving the list.

The emoji picker starts with your frequently used emoji, ranked from what you use here and Slack's own list. The "Add emoji" in it turns a picture into a custom emoji, or gives an emoji a second name. It works in the demo only and waits for a check on real accounts: until then, add them in Slack.

Preferences chooses the layout: Clean, or Compact without profile photos and with less space. It also chooses whether a channel opens at the newest message or where you left off, and whether viewing it marks it as read; marking everything as read can ask first. Messages of only emoji show them larger, unless you choose to show emoji as Unicode or plain text. A hex colour value such as `#1264A3` has a square of its colour beside it. The line saying who is typing and these squares can be turned off. The one-click reactions on a message are your most used, three of your own or none, and you can set a default skin tone. These choices are kept on this computer.

"Drafts & sent" in the sidebar lists the text you have not sent in channels, direct messages and threads, with the files waiting beside it and unsent voice clips. A message that did not go is kept over a restart: it shows in its conversation with Retry and Delete, and here as "Not sent". A row opens where it belongs, Send opens it there and sends it as the message box would, and Delete removes the draft with its files and recording. Its Sent tab lists your own messages, newest first, and opens each in its context. "Save as draft" in the box's + menu puts its text aside and empties it, several per conversation or thread. A button over the box brings one back, and they are listed here too. The drafts are those of this computer.

### Sidebar

Unread messages, Threads, Later, Drafts & sent and People at its top can each be hidden, from their right-click menu or Preferences; hidden ones are under More on the rail, with their marks.

The Unread messages view can be sorted, filtered and limited to chosen sidebar sections, and then marks read only what it shows.

A group direct message with a name of its own shows it, and is found by that name or by its people.

A conversation's member list can be copied as names, one a line.

In a window too narrow for the sidebar, Cmd+Shift+D or the button at the start of the header shows it over the messages.

Right-click a conversation to view its details or profile, mark it read, star or move it, mute it, set its notifications, copy its name or link, leave a channel or close a direct message. "Manage my sidebar", beside the compose button, shows all conversations, unreads only, mentions only or active only (something in the last 30 days, and always what is unread, starred, open or has a draft), and hides muted ones. Each section's menu has its own filter, which wins over the sidebar's, and a magnifier on its header (also "Find in section" in that menu) finds its conversations, hidden ones included. The open conversation always shows, and a row you just read stays until the pointer leaves the sidebar. These choices are kept on this computer.

A conversation can open in a window of its own, with its messages, thread and message box: Cmd+click it in the sidebar or the DMs list, or use "Open in new window" in its menu. A thread can have a window too, from the button on its pane or a message's More menu. Search, profiles and details show in the main window, and the windows are not restored after a restart.

Unread direct messages from your VIPs, and mentions by them that arrive while the app runs, gather in "VIP unreads" at the top of the sidebar.

Drag a conversation onto a section to move it there, onto Starred to star it, or back onto Channels or Direct messages to take it out. With nothing starred there is no Starred section: use Star in the menu. Drag a section's header to move the section. The menus do the same: "Move to" and "Remove from section" on a conversation, "Move section up" and "down" on a header. A section can have an emoji, set when you create or rename it, and its own sort: alphabetical or by recent activity. "Manage my sidebar" sorts the whole sidebar, and "Bulk manage conversations" there moves several at once. "Clean up channels" lists the channels you have not read or opened here for 30 days to a year, to leave or mute the ones you pick after a confirm. Section order and each section's own sort are kept on this computer, per workspace: other Slack clients keep theirs.

### Channels

The channel browser (Cmd+Shift+L) sorts by name, age or number of members, shows public, private or archived channels, and can hide yours. In a large workspace it lists 3,000 channels you are not in at a time, with "Load more" for the rest. A channel you are not in opens as a preview, there and from search results: you read it without joining, and only Join joins. Above a channel's messages, its bookmarks: add links and folders, then open, edit or remove them. A channel's settings rename it, set its notifications, leave it, and archive or unarchive it, as far as Slack allows you. An archived channel leaves the sidebar and can still be read, with Unarchive in place of the message box.

### Direct messages, Activity and Later

The DMs list has "Find a DM", which matches people by any of their names, and an "Unreads" switch. Activity lists mentions, thread replies and reactions, with tabs per kind, the same "Unreads" switch and, on the All tab, a menu that chooses which kinds show. Later has In progress, Archived and Completed tabs. In progress items can be completed, given a reminder or removed, and completed items moved back. A reminder that falls due notifies you and counts on the Later tab and the Dock icon until you complete or move it. Archiving an item and moving it out of the archive are not built yet. The "Unreads" switches and the kinds menu are kept on this computer.

### Search

Cmd+K opens a menu to jump to a conversation, complete filters such as `in:`, `from:`, `with:`, `is:` and dates, or repeat a recent search. Results are split into messages, files, channels and people, and a message opens in its context. Messages and files sort by relevance, newest or oldest. Chips under the tabs filter by person, channel or direct message, date and content without typing modifiers, and the channel results can show only your channels. Preferences > Advanced leaves channels out of message and file results, per workspace and on this computer; the results say how many are hidden and can show them. In the default order Slack does not say where files were shared, so those stay and the Files tab says so.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/search-dark.png">
    <img src="docs/images/search-light.png" width="600" alt="The search menu with recent conversations and filters">
  </picture>
</p>

### People

Click a person's name or photo for their profile card, and "View full profile" for the rest, in the pane on the right: how to reach them, their local time and the workspace's own fields. Edit your own full name, display name, title and phone there; custom fields are changed in Slack. Its More menu copies the name, member ID or a link to the profile, and a profile link of a workspace you are signed in to opens here. Cmd+Shift+E, or People in the sidebar, lists the people you have come across and the user groups, and finds anyone in the workspace. A group mention opens the group and its members. Before you mention someone who is not in the channel, it offers to invite them (in channels of up to 500 people). Adding people to a channel also takes a pasted list of names or emails, or a user group, and adds nobody before you press Add.

VIPs are the people whose messages should always reach you. The list is your Slack one, under Preferences > VIP, and Activity can show only what they did. Changing the list from the app waits for a check on a real account: until then, add or remove VIPs in Slack.

### Pictures, GIFs and files

Images and GIFs show in the conversation, can be folded away one by one or all at once with `/collapse` and `/expand`, and open in a viewer with zoom and rotate, where Left and Right step to the previous and next one. With animations off, GIFs play only under the pointer and custom emoji stand still. Find a GIF to send in the emoji picker's GIFs tab or with `/gif`. Upload files with Cmd+O, drag and drop or paste. Before sending you can rename them, describe pictures and change their order by dragging or with Option+Left and Right. A preference reminds you to describe a picture that lacks a description. Download the files others send, one by one or all of a message's at once. A screen reader says the description a picture was sent with. Text files and snippets show their first lines in the message and open large. On macOS, PDFs up to 50 MB open large too, a page at a time, and a screen reader can read the text of the page. Create a text snippet of your own, with a title and a type, from the + menu or with Cmd+Shift+Enter in a message box, and edit it later in the browser from its menu. Links get previews, and you can hide the ones on your own messages. Videos, voice clips and audio files play in the message or the thread, with seek; videos have a sound switch and open large, audio has speed, and Preferences sets the one it starts at. A clip plays on in a bar under the window when its message is out of sight. You can record a voice message in a channel or thread, play it back, and send it as an audio file (on Windows and Linux not yet tried with a real microphone; on Linux it also stops, and is kept, when you switch to another window); a microphone marks where one is still unsent.

The Files view lists the files you can see, with search and filters by type and person, and opens on the files you looked at recently on this computer. A conversation's "Files and links" tab lists what was posted in it, newest first. A row in either opens a picture, text file or PDF large or downloads the file, and can be shared, copied as a link or traced back to its message. A picture can also be copied itself, from its row, the large view or by right-clicking it in a message. Links are not listed for group messages. "Edit tabs", under the "+" after the tabs, hides or reorders Files and links and Pins per conversation, for you and on this computer. You can delete your own files from a message, a row in either list or in search, or the large view, after a confirm.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/picture-dark.png">
    <img src="docs/images/picture-light.png" width="600" alt="An image in a channel">
  </picture>
</p>

### Notifications and tray

System notifications follow your global and per-channel levels, keywords, pause and schedule, which stay in sync with other Slack clients. Preferences > Notifications lists the conversations that differ from the defaults or are muted, to change or reset each one. Preferences also has choices kept on this computer: whether replies in followed threads notify you, whether notifications show the message text, a sound each for direct messages, mentions and keywords, and everything else, one for VIPs' messages, and whether messages in the conversation you have open play that sound too. On Windows, a notification also flashes the taskbar button until you open the app, unless you turn that off. A reply in a thread you follow notifies you too, as far as the app knows that you follow it, and `@channel`, `@here` and `@everyone` in a thread reach only its followers. Preferences can also play a sound when you send a message, off by default. A notification goes away once its message is read, here or in another client, or deleted. Direct messages and mentions from VIPs come through a pause or the schedule unless you turn that off. Closing the window leaves the app running, with a tray icon (in the menu bar on macOS) that shows unread messages and mentions, pauses notifications and quits the app. The Dock icon shows a count, and so does the taskbar button while the window is open. The Dock icon, the tray or a notification brings the window back. Preferences has a switch for the tray icon. On Windows and Linux, closing the window quits when the tray icon is off or the desktop cannot show it.

### Status and availability

Your avatar at the bottom of the rail opens your profile menu: update or clear your status, set yourself as away or active, pause notifications, open your profile, Preferences and sign out. A status has an emoji, a text and an end: one of Slack's usual times or a date and time you choose, and it can pause notifications until then. The dialog suggests the statuses you used last on this computer. The emoji also shows beside names in search results, pinned messages and the @ list. Hovering it says what it means and until when. In a direct message, a line above the message box says when the other person is away, has paused notifications or has a status that ends, and until when.

### Workspaces

Sign in to Slack in a separate window and stay signed in to several workspaces at once. Switch between them on the left rail or with Cmd+1 to Cmd+9. Drag their tiles, or use "Move workspace up" and "down" in the workspace menu, to change the order, which Cmd+1 to Cmd+9 follow. It is kept on this computer.

On a company network the app uses the proxy set in the system settings (on Linux, the `HTTPS_PROXY` variable) and trusts the certificates your computer trusts. Automatic proxy scripts (PAC) are not supported yet.

### Keyboard and appearance

The main actions have shortcuts, listed with a find field under Cmd+/ (also in the workspace menu). On macOS the menu bar has them too, under File, View, Go, Window and Help. A focused message takes single keys (E to edit, R to react, T or Right for its thread, Left back from a thread, Home, End and Page Up and Down to move, with Shift by day), Cmd+Shift+\\ reacts to the newest message without one, Cmd+Shift+S opens the workspace menu, Cmd+Shift+J opens the downloads folder, Cmd+Option+S (Ctrl+Alt+S) has a screen reader say what is unread in every workspace, Ctrl+Cmd+F (F11 on Windows and Linux) goes full screen, and F6 moves between sections. Preferences (Cmd+, or the workspace or profile menu, the tray menu and, on macOS, Settings in the app menu) has light, dark or follow the system, color presets and a custom theme of four colors (navigation, selected item, presence, badge), with the sidebar in the navigation color if wanted, for all workspaces or one each. On a custom or imported theme, text and markers in the sidebar, rail and top bar are adjusted where needed to stay readable. Themes can be copied and pasted as text, and a theme sent in a message can be applied. It also has zoom, notifications and the tray icon, and sets full or display names, a 12 or 24-hour clock, whether Enter sends or starts a new line, whether Up in an empty box edits your last message or moves to the message list, the time "Tomorrow" and "Next week" reminders use, the app's or the system's font, whether link previews and file and picture previews are drawn, whether pictures start folded, and how channels are sorted. Under Navigation you hide, show and reorder the rail's Home, DMs, Activity, Later and Files, by dragging or with arrows; hidden ones are listed under More, and Home cannot be hidden. The rail can show icons only, also from its right-click menu; the names stay in tooltips. That is kept on this computer for all workspaces. The window opens where and as large as you left it (on Windows and Linux only its size is kept). The sidebar and thread widths you drag are remembered, as far as the window has room. Advanced has the Enter choice, the channels left out of search and the tray icon switch, starts the app at login (the installed app only) and chooses where downloads are saved; while that folder is unavailable, they go to Downloads. Accessibility always underlines links to websites, reduces motion, and announces incoming messages in the conversation or thread on screen to a screen reader. These are kept on this computer. Shift+Up in an empty message box focuses the newest message, to move through them with the arrows. There are VoiceOver labels on macOS, and the message, suggestion or emoji you move to is read out. Screens are tested for names, keyboard use, dialogs and Reduce Motion ([the bar](docs/accessibility.md)). On Windows and Linux, use Ctrl where this page says Cmd. Home, DMs, Activity, Later, Files and More are Ctrl+1 to 5 and Ctrl+0 on macOS, and Alt with the same digits, or Ctrl+Shift with them, on Windows and Linux, where Ctrl+T also jumps, Ctrl+W closes the window and Ctrl+Q quits. Cmd+Shift+W reopens the conversation window closed last in that workspace (also in the Window menu on macOS). Ctrl+Page Up and Ctrl+Page Down step through the ones shown.

## What is missing

- Buttons and menus on app messages in channels, and app dialogs ([#103](https://github.com/CasperVerswijvelt/rusty-slack/issues/103))
- Scheduled messages and drafts synced with other Slack clients ([#69](https://github.com/CasperVerswijvelt/rusty-slack/issues/69))
- Recording video clips ([#106](https://github.com/CasperVerswijvelt/rusty-slack/issues/106)): works in the demo, off on real accounts until checked on a real camera
- Changing the order of bookmarks, changing a public channel to private and setting who may post: they work in the demo, off on real accounts until Slack's requests are known
- Voice messages on Windows and Linux checked with a real microphone ([#128](https://github.com/CasperVerswijvelt/rusty-slack/issues/128))
- Filtering search results by file type, limiting message results to your channels or excluding automations, and picking more than one person or place in a filter
- Auto-update ([#59](https://github.com/CasperVerswijvelt/rusty-slack/issues/59)). The app tells you when there is a new stable release.

Huddles, canvases and lists are not planned for now. Windows and Linux have only run with demo data.

## Status

This is an early version, developed on macOS. It signs in with the session of Slack's web client. That is not a supported way in: it can stop working, and your workspace may raise a security alert. The session token is kept in the macOS Keychain or the system's keyring. Not affiliated with Slack.

| Measured on Apple silicon Macs | Rusty Slack | Slack desktop |
|---|---|---|
| App size on disk | 51 MB | 312 MB |
| Memory | 189 MB (demo data, headless) | 674 MB (normal use) |
| Time to first frame | 112 ms (demo data, no cache) | not measured |

The memory figures are not like for like. See [how these were measured](docs/measurements.md).

## Build from source

The toolchain is pinned in `rust-toolchain.toml`. On Linux, install the [system packages](docs/platforms.md#build-from-source-on-linux) first.

```sh
scripts/run          # build and start with your account
scripts/run --demo   # generated data, no account
```

Tests run with [cargo-nextest](https://nexte.st): use `cargo nextest run`, not `cargo test`, because app tests set process-wide state and need one process each. No test may depend on how fast the machine is: see [slow run](docs/platforms.md#slow-run).

| Folder | Contents |
|---|---|
| `crates/slack-api` | Slack web API client and realtime socket |
| `crates/store` | SQLite cache |
| `crates/core` | sync, state, message parsing and commands |
| `crates/auth` | session storage and the sign-in helper |
| `crates/camera` | camera recording |
| `crates/pdf` | PDF pages as pictures (macOS) |
| `crates/app` | the UI, built with [Rune](https://github.com/anomalyco/rune) |

## License

[MIT](LICENSE). Inspired by [rusty-teams](https://github.com/danieldaeschle/rusty-teams).
