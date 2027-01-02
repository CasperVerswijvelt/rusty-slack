Fifth beta of 0.2.0, with voice messages, a much larger Preferences, custom themes and sidebar filters.

## Upgrading from beta 4

- Quit Rusty Slack first (closing the window keeps it running), then replace the app.
- The cache is fetched again. Sign-in, drafts and settings stay.
- On macOS, the system asks for the microphone the first time you record a voice message. It does not ask for the camera yet.
- You now get notifications for replies in threads you follow.
- Coming from beta 3 or older? Also read the upgrade notes of [beta 4](https://github.com/CasperVerswijvelt/rusty-slack/releases/tag/v0.2.0-beta.4).

## New

**Voice messages (macOS)**
- Record in a channel or thread, play it back and send it as an audio file.
- An unsent recording is kept, also after a restart, and a microphone marks where it is.

**Video clips (macOS, demo only for now)**
- Record in the message box, play it back and send it as a video file. In the demo the camera is a made-up one.
- On real accounts the video button stays off until recording has been checked on a real camera.

**Threads view**
- Reply, react, edit, save and open the message menu right in the Threads view. It updates live.

**Accessibility and menus**
- Messages with tables, cards or files, drafts, uploads and errors are read by a screen reader, and lists work with the arrow keys.
- macOS has File, View, Go and Help menus. The menus of a conversation have more actions, such as Star, Mute and Copy.

**Conversations in their own window**
- Choose "Open in new window" in a conversation's menu, or Cmd-click it (Ctrl-click on Windows and Linux).
- Cmd+Shift+W (Ctrl+Shift+W) opens the window you closed last again.

**Messages**
- A bar shows how many unread messages are above and since when. Click it to go there and mark the conversation as read.
- Right-click a message for its menu.
- Click a mention to open the person or the channel. Slack message links of a signed-in workspace open in the app.
- Spell check in the message boxes and while editing.
- You are asked before `@channel`, `@everyone` or `@here` goes to a channel with six or more people.
- A channel you are viewing without being in it has a Join button.
- Typed `www.` addresses are sent as links.
- Hover a grouped message to see its time, and any time for the full date.
- A thread shows who replied and when the last reply came. A reply that was also sent to the channel shows what it answers.
- Quotes, underline and strikethrough look as they should, and dates show in your own time zone.
- People who join or leave one after another take one line.
- Type `- ` or `1. ` to start a list. Send `+:emoji:` to react to the latest message.
- A very long paste can be sent as a text snippet.
- The emoji picker starts with the emoji you use most.
- `/me` messages read in italics.
- A group DM with its own name shows that name.
- A voice or video clip keeps playing in a bar under the window when you move to another conversation.
- Tables from apps show as real tables, with more rows on request.
- Editing a message or a draft keeps the dates in it.

**Pictures and files**
- Go to the next or previous picture in the large view with the buttons or the arrow keys.
- Pictures in link previews and app messages open in the large view too.
- Download all files of a message at once.
- Give a file a name and a description before sending, and change the order.
- Delete your own files.
- Copy a picture to the clipboard.
- Files waiting to be sent are kept when you quit, except pasted pictures.

**Keyboard**
- Cmd+/ (Ctrl+/ on Windows and Linux) shows all shortcuts. New ones include reacting to a message and switching views.
- Typed emoticons such as `:)` become emoji. Undo brings the text back, and Preferences has a switch.
- Three backticks at the start of a line start a code block.
- Cmd+Z (Ctrl+Z on Windows and Linux) in an empty message box takes back the message you just sent, within 15 seconds.
- Many slash commands now work inside the app, such as `/msg`, `/search`, `/people`, `/snippet` and `/shortcuts`.

**Search**
- Sort messages and files by most relevant, newest or oldest.
- Filter results by person, place, date and what they contain, with buttons that stay in step with what you type.
- Show only your own channels on the Channels tab.
- Suggestions for `with:`, `is:`, `on:`, `before:`, `after:` and `during:` while you type.

**DMs, Activity and Later**
- Find a direct message by name, and show only unread ones.
- Activity can show only unread items, you choose which kinds All shows, and older items can be loaded.
- Later has In progress, Archived and Completed tabs. Archiving itself is not possible yet.

**Sidebar**
- Right-click a conversation to mark it read, star, move or mute it, set its notifications, copy its name or link, leave it or close a direct message.
- Show all conversations, unreads only or mentions only, for the whole sidebar or per section, and hide muted ones.
- Hide conversations without activity for 30 days with "Active only". It is off until you choose it.
- Sort and filter Unread messages.
- Hide the items at the top you do not use, such as Threads or Later. Hidden ones are under More.
- Show the left bar with icons only.
- Copy the names of a channel's members.

**Away and status**
- Set yourself as away or active from the workspace menu.
- Pick a recent or suggested status, let it clear at a date and time you choose, and pause notifications until then.
- Hover someone's status emoji to read it.
- In a direct message, a line above the message box says when the other person is away, has paused notifications or has a status.
- Click your own picture at the bottom left for a menu with your status, profile and preferences.

**Preferences**
- Light, dark or follow the system.
- A custom theme of four colors, for all workspaces or one each. Copy and paste themes as text, or apply one sent in a message.
- Full or display names, 12 or 24-hour clock, what Enter does, and whether pictures and previews start folded.
- A compact message layout, without photos and with more messages on screen.
- Choose where a channel opens, whether viewing it marks it as read, and whether marking everything as read asks first.
- Larger emoji in messages without text, your own one-click reactions, a default skin tone, and animations that play on their own or only on hover.
- Choose what the Up arrow does, the default reminder time, and the app or system font, and turn off previews of links or files.
- Turn spell check off, and choose the speed voice messages play at.
- Start at login, and choose the folder downloads go to.
- Accessibility: underline links, reduce motion, and have new messages in the open conversation announced to a screen reader.
- Also open it from the workspace menu, the tray menu or, on macOS, the app menu.

**Accessibility**
- Screen readers hear the message you are on with its actions, and the chosen entry in suggestions, search, people lists and the emoji picker.
- Arrow keys in the emoji picker, and a clear ring around whatever has the keyboard focus.
- Better contrast for quiet rows, borders, stars and warnings, in every theme.
- The sidebar and the tab rail are one Tab stop each, with arrow keys inside. F6 moves between the parts of the window, and a dialog gives the focus back when it closes.
- More room for messages when zoomed in, and the system text size counts.

**Arranging things**
- Drag a conversation to another section, and drag sections into the order you want.
- Give a section an emoji and its own sort order.
- Move many conversations at once with "Bulk manage conversations".
- Choose which tabs show on the left and in which order. Drag workspaces to reorder them.

**People**
- Open a profile from any name, photo or mention, and from there the full profile with contact details.
- Edit your own name, display name, title and phone.
- A People view (Cmd+Shift+E) to find people and user groups. Click an @group to see who is in it.
- Mentioning someone who is not in the channel offers to invite them.

**Channels**
- Sort the channel browser by name, age or members, and filter it by public, private or archived.
- Look at a public channel before you join it.
- Read archived channels without joining, and unarchive them.
- Edit and remove bookmarks, and group them in folders. Dragging them into another order is not possible yet on real accounts.

**Files**
- A Files view and a "Files and links" tab in each conversation, with filters by type and person, and search.
- Text files and snippets show their first lines in the message and open in the app with line numbers.
- PDF files open in the app on macOS.
- Create a snippet with Cmd+Shift+Enter (Ctrl+Shift+Enter on Windows and Linux) or from the + menu.

**Notifications**
- Optional sound when you send a message, off by default (Preferences).
- Replies in threads you follow notify you, as far as the app knows that you follow them.
- Messages from your VIPs notify you during a pause, and have their own section at the top of the sidebar. Choosing your VIPs still happens in Slack itself.
- `@channel`, `@everyone` and `@here` in a thread reply only notify its followers.

- Choose on this computer whether thread replies notify you and whether notifications show the message text.
- A sound of its own for direct messages, mentions and everything else.
- A reply in the thread you have open on screen stays quiet.
- A notification goes away once you have read the message.
- You can have a sound for new messages in the conversation you are looking at (off by default). On Windows the taskbar button flashes.
- A reminder that is due notifies you and counts on the badge.

**Drafts & sent**
- All unsent messages and voice recordings of this computer in one list, to open, send or delete.
- "Save as draft" puts your text aside, several per conversation.
- Everything you sent, newest first. Click one to go there.

**Look**
- New icons in the sidebar, the channel header and the views.
- A new search bar in the title bar that grows into the search menu.
- Color presets now also tint the sidebar in dark mode.
- The sidebar and thread widths you drag are remembered. On macOS the window opens where you left it, on Windows and Linux with the size it had.
- Works behind a company proxy, and trusts the certificates your system trusts.

## Fixed

- Muting, notification choices and pausing are no longer undone by an older answer from Slack.
- Custom emoji added or removed elsewhere show up right away, and names in any script are drawn.
- Switching back to a channel no longer makes rows glide.
- A channel you leave or join while the app is syncing no longer comes back or disappears.
- An edit is no longer lost when you switch channels or close the thread before saving, or quit the app.
- The message list stays at the bottom when a message is saved while its channel loads.
- Sidebar rows no longer jump while a section is folding.
- Scrolling past pictures is smoother.
- New messages in a very long channel no longer slow the app down, and search and the emoji picker open faster.
- Sending to a channel that was archived in the meantime is refused and keeps what you wrote.
- A message that could not be sent is kept, also after a restart, with Retry and Delete.
- A forward that is refused keeps the note you typed with it.
- Switching workspace with Cmd or Ctrl+1 to 9 works on French and Belgian keyboards.
- Jumping to a message puts it exactly in the middle.
- A "Pinned" label that loads late no longer moves the message you are reading.
- Quitting while the disk is full asks first when something you typed is not saved.
- In a small window or at 200% zoom, the channel list can be shown over the messages.
- A new section no longer shows twice for a moment.
- A page that fails to load says so and has a Try again button everywhere.
- In a narrow window the message toolbar no longer covers the date at the top.
- In a small window or at 200% zoom, the Send button stays in view and sidebar tabs that do not fit go under More.
- Thin lines in menus no longer disappear on screens without Retina.
- Selected message text is now visible in light mode.
- The file picker for uploads now opens.
- Notices at the bottom are no longer dimmed behind an open dialog.
- A settings file that cannot be read is copied aside before it is overwritten, and a failed save now says so.
- Emoji codes right after Chinese, Japanese or Korean text, and addresses typed without `https://`, are now handled correctly.
- Enter on an empty New message no longer does anything.
- The text of a recording, chosen GIFs and a new message to someone are kept when you quit.
- On Windows and Linux, Alt+Left and Alt+Right move by word while you type instead of leaving the conversation.
- After you join a channel from a thread or preview, the cursor is in the message box.
- Pictures inside messages from bots and apps are shown.
- In a small window or at 200% zoom, the channel list can be opened over the messages.
- Unusual messages show their text instead of an empty row, and one odd item from Slack no longer keeps a page from loading.
- Retrying a message after a lost connection first checks whether it already arrived, so it is not sent twice.
- Drafts and unsent messages survive a damaged cache file.
- The app reconnects within seconds after sleep, and stays usable when Slack limits its requests.
- Workspaces with thousands of channels scroll and update much faster.
- Channels full of pictures use about a third less memory, and the pictures you look at load first.
- Time menus open at the chosen time.
- Back and Forward return to the same place in search results and lists.
- The Threads list catches up after a lost connection.
- Drafts keep underlined text.
- Clean up channels you no longer read: leave or mute several at once (Manage my sidebar).
- Messages of apps with headings, tables and task lists show as they should.
- Files opens on what you viewed last.
- Add several people to a channel by pasting names or email addresses.
- Unread messages can be limited to chosen sections, and a section can be searched.
- A thread can open in its own window.
- While you read older messages, a button above the message box shows how many new ones came in and takes you there.
- Windows and Linux: one title bar instead of two, and a window that fits the screen.
- Preferences: a list of conversations with their own notification setting, a sound for VIPs, a switch for who is typing, colour swatches beside hex values, emoji as plain text.
- Hide or reorder the tabs under a conversation's name, and copy a link to a profile.
- Channels can be left out of search results (Preferences, Advanced).
- Text stays readable with any custom theme.
- Screen readers can read the text of PDF pages in the preview.
- On Windows and Linux, the spell check languages can be chosen.
- Voice messages can be recorded on Windows and Linux.
- Logging out keeps drafts and unsent recordings on Windows and Linux.

## Not finished yet

- Buttons and menus of apps in channels, and app dialogs, still do not work. They are built but switched off until they have been checked against real Slack.
- Video clips are not on for real accounts yet. The real camera, its permission prompt and the sound of a video are untested.
- Video recording is not available on Windows and Linux. Voice messages arrive in Slack as ordinary audio files, not as Slack clips.
- Voice recording has only been tested with a fake microphone. The real microphone and the permission prompt are untested, so please report problems.
- Much of what is new has only been tested on demo data and automated tests, not on a real account. This includes thread notifications, the sidebar actions and themes copied from Slack.
- On Windows and Linux, clips have still never been played and spell check has not been tried.

## Install

Windows and Linux have only run with demo data.

- macOS (Apple silicon): open the DMG and drag Rusty Slack to Applications.
- Windows: unzip and run `rusty-slack.exe`. The build is not signed. It needs the WebView2 runtime, which current Windows includes.
- Linux: unpack the tar.gz and run `rusty-slack`, or make the AppImage executable and run it. See [the system libraries](https://github.com/CasperVerswijvelt/rusty-slack/blob/v0.2.0-beta.5/docs/release.md#linux-host-needs). Playing clips needs GStreamer (optional).

**Full changelog**: https://github.com/CasperVerswijvelt/rusty-slack/compare/v0.2.0-beta.4...v0.2.0-beta.5
