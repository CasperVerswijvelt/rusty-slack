# Review later

Defaults taken while you were away, for you to judge: the choice, `alt:` the alternative, `cost:` of changing it when that is not small. What you judged is in [decisions.md](decisions.md) and is not repeated here. Checks still to run on a real account are in issues #69, #106, #128, #133 and [live-testing.md](live-testing.md#still-to-try-on-a-real-account).

## Judge first

- `/remind` and unknown commands go to Slack (`chat.command`), not into Later as your scope said · alt: parse it here into `saved.add` · cost: a time grammar and a carrier message.
- A muted conversation never notifies, DMs and mentions included; its row is dimmed, not bold, and keeps the mention badge · alt: mentions still notify.
- Global levels are Everything, Mentions and DMs, Nothing (silences DMs too); a channel at Everything notifies thread replies only as at Mentions · alt: Slack's two levels; every reply.
- Messages shown in Unreads, Threads, Activity and Later are never cached, so these views are empty offline · alt: cache them · cost: a schema and invalidation.
- Section collapse is kept on this computer only; a collapsed section still shows its unread rows and the selected row · alt: a guessed server field; hide all rows.
- New message finds only people already known here (the To field says so) · alt: edge `users/search`, as `@` does.
- At first start: layout Clean, a channel opens at the newest message and is marked read (in view, at the bottom, window focused, after 1 s) · alt: Compact; mark on Esc only.
- "Don't clear" offers no pause, so "Vacationing" does not pause notifications as in Slack · alt: an endless pause.
- A moved row folds out and in, moved sections and rail tiles glide (250 ms); not yet judged live · alt: at once, or a slide.
- The restyled sidebar, header and view icons were judged by a reviewer, never by you · alt: a mockup round · cost: redrawn shapes.
- Bookmarks "More" and the scheduled editor were built to Slack's pattern without a mockup · alt: mockup first · cost: possible rework.
- Screen reader announcements are on, for the conversation or thread on screen only · alt: off, or every conversation.
- Editing a scheduled message creates the new one before deleting the old (a failed delete leaves both and says so) · alt: delete first, risking the message.

## Sidebar and navigation

- "Find in section" is a small dialog; an empty field lists the whole section, closed direct messages are not in it. The header's magnifier shows under the pointer only and is no stop for the arrows: keys use the section's menu · alt: a popover on the header; a focusable button.
- If the section list fails or is empty, the built-in Channels and Direct messages show and section writes toast an error · alt: local-only sections.
- A section's channels past Slack's first page show under Channels · alt: follow the cursor.
- Sort is "Same as sidebar", Alphabetical or Recent activity (DMs: the last two, starting at Recent); Slack's Priority is left out and `priority`, `recent_dms` read as Recent.
- Section order and sorts are in a store table that survives a cache reset · alt: `settings.json`.
- (superseded 2026-12-26: built, see "Sidebar "Active only"") Slack's "Active only" filter is left out · alt: build it.
- A row drag shows no empty Starred section as a target; star from the menu · alt: show one while dragging.
- A dragged item dims to 40% in place; the drop line is white on the rail, blue in the sidebar · alt: hide it; blue on both.
- Preferences > Navigation rows move at once · alt: glide them.
- Hidden rail tabs are listed on top of More, and Activity's badge moves to More · alt: no badge while hidden.
- "Create section" from bulk manage closes that dialog first · alt: name it inside.
- A row menu has Open in new window, View channel details or View profile, Mark as read, Star, Move to, Mute, Notifications, Copy, Leave or Close; a section header menu has Rename, Delete, Create section, Filter, Sort, Collapse all · alt: Slack's full menus.
- Section collapse animates its height; views swap at once · alt: no animation.
- A draft pencil marks channel rows only, not threads; a mention badge wins · alt: thread drafts too.
- "Add channels" is the last row of Channels and hides when it collapses · alt: always visible.
- A move or star removes the channel from every section that lists it, and still inserts into a target that already has it · alt: only the shown one; skip the insert.
- Option+Up/Down walk visible rows (Shift: unread only) from the shown place, without wrapping; from the composer too, not under menus · alt: wrap.
- Beside a DMs, Activity or Later list, Option+Up/Down walk its conversations once each and open the channel, not the item · alt: open the item as a click does.
- Back and Forward keep 50 places per workspace (not thread panes) with their side list, and the search results, view lists and side lists return to their scroll place (a row and an offset; any other open starts at the top); the sidebar row is not selected under a view or the search results · alt: unbounded, restore on every open.
- Back to People keeps the highlighted person. With none kept it is the first person in view there · alt: no highlight until a key.
- Back and Forward skip conversations you left; Recent lists the same visits as Cmd+K · alt: a full history list.
- The rail has Later; More opens Unreads, Threads and Browse channels beside its item, and the sidebar's hidden top items (below).
- DMs, Activity and Later list in the sidebar column with the pick beside it; Unreads, Threads and Files take the pane (the rail then selects nothing) · alt: all in the pane.
- Side list rows are compact (DMs two lines, Activity three, plain text) · alt: full message rows with reactions.
- Rail menus: Preferences and Sign out are in both, status and pause only in the avatar's; Tab and Enter, no arrows; pause opens beside; "You" until the profile loads · alt: arrow keys.
- "VIP unreads" does not fold, has no menu, ignores the filter, sorts newest first; a read row stays while the pointer is over the sidebar · alt: as any section.
- Deleting a section that another client already deleted counts as done, with no toast · alt: show the refusal.

## Messages

- The hover toolbar is built only for the hovered or focused row (building it on every row cost 40% scroll speed).
- With no room above, the toolbar goes below the row in Compact; over a message taller than the area it sits at the top · alt: cut off as Slack; no toolbar.
- The composer takes focus when a conversation opens and your own send jumps to the bottom · alt: neither.
- Inline edit buttons say "Cancel" and "Save" · alt: "Save Changes".
- Message keys are plain (E, R, T), none with modifiers; focus drops when the list is covered; the thread pane has no T · alt: keep focus across a modal.
- Mark all read shows at once, sends 1.2 s apart (Undo too), honours `Retry-After`; a failure toasts and the server value wins · alt: in parallel, likely rate limited.
- Mark unread and Mark all read follow Slack's read position only; local marks show optimistically · alt: track own echoes (four review rounds of races).
- Self mentions and `@here`/`@channel` are tinted yellow, other mentions in the link colour; search hits are yellow at 40% · alt: tokens.
- The typing line is always reserved under the composer, so the thread composer sits a little higher than measured.
- "Show more" state lives in the app and is lost on restart (`text_long` rows: over 700 characters or 5 lines) · alt: core state.
- Previews are at most 360 px (no size: 360 x 200), Block Kit 600 px wide with two field columns · alt: no cap.
- Block Kit with text replaces the message text; blocks without text leave the text in place · alt: always show the text too.
- A forward card shows the plain text, not `rich_text` · alt: draw it · cost: a renderer.
- A card without a colour uses `card_bar` #dddddd light, #4a4d52 dark, not Slack's near invisible token.
- A forward cannot be hidden as a link preview; only your own loaded link previews can · alt: any with a link.
- Hiding a preview renumbers the rest and restores on failure; an attachments-only change is not marked "edited" · alt: trust Slack's flag.
- The hide X shows on card hover (else only by Tab) · alt: built on hover only.
- Pinned rows are tinted (#fef9ed / #302d21) and replace the saved tint, with a red pin and "Pinned by" · alt: one tint.
- A "Pinned" line that comes late holds the first row in sight of the channel list only; a reply in the thread pane moves down by the line · alt: hold the thread too · cost: the same check on its rows.
- "Saved for later" sits above a saved message, also in views · alt: a row tint.
- The toolbar has Save; More is on every message with Remind me and Save; A saves, M opens reminder times · alt: More on yours only.
- "Mark unread" sits under Save for later · alt: first, as Slack.
- A quick reaction you gave is filled; More lists Forward and Copy link after Save for later · alt: Slack's order.
- Option-click acts on the whole row; thread replies have no Mark unread · alt: mark thread read state.
- Avatar initials, custom emoji boxes and rail initials swap to the picture without a fade, which rebuilt the list while scrolling · alt: fade again · cost: rebuilds.

## Reading and layout

What Slack documents and what is a guess: [reference/preferences.md](reference/preferences.md).

- Compact keeps the font size with less white space · alt: smaller text.
- Asking before "mark everything read" is off · alt: on.
- The text of that question is ours · alt: Slack's, once known.
- Large emoji: on, 32 pt, 1 to 23 emoji only, own line in Compact; typed Unicode emoji are not enlarged · alt: other limit or size; count Unicode.
- Animations are on; off, a GIF plays under the pointer and in the large view, custom emoji never · alt: play emoji on hover.
- An animated picture or emoji in view keeps moving while the window is open but not in front (about 1.6% of a core) · alt: pause it · cost: a visible change.
- The animation switch is in Messages, under Pictures · alt: Accessibility, as Slack.
- One-click reactions start as your most used · alt: three of your own, or none.
- Skin tone is your account's until picked here; it applies to picker, `:` and one-click inserts · alt: per emoji.
- The emoji picker takes the window's height only where it cannot fit whole in the window (below about 534 pt). Just above that it gets the room beside its button, which can be less than a lower window gives it · alt: take the taller of the two · cost: needs the button's place, which the view does not have.
- In a narrow pane the hover toolbar drops below the stuck day chip, and the next day's chip on its way up · alt: over the chip.
- Scrolled up, a pill above the box says "N new messages" (accent, "99+" above 99) or "Latest messages" (neutral), in the day chip's look with a down arrow. Built without a mockup · alt: other words or look.
- It is centred, 8 above the box (over a toast while one shows), 28 high and as wide as its words (all at 125%) · alt: at the right; a taller press target.
- A toolbar that would lie over the pill sits just above it, off its row · alt: the pill steps aside (it then cannot be reached from the rows under it).
- "Latest messages" shows only more than a view height from the bottom. The count starts at the newest message known when the list opened: what was unread then belongs to the New line and the bar · alt: count the unread too.
- A window jumped into history always offers it, counting what arrived since the jump. End on a focused message there loads the latest page and focuses the newest message; in any other window End goes to the newest loaded one as before · alt: End leaves a jumped window alone.
- Not counted: arrivals missed during a reconnect while jumped, or in a conversation the sidebar lacks, and a reply sent to the channel after its post in a jumped window. A jumped channel does not announce new messages · alt: count and say them · cost: a request after each reconnect.
- Near an open edit box a toolbar under it goes no higher than the box's row, over its own row's first lines and, just above the latest pill, over the pill; one above it reaches no further than where the box starts · alt: no toolbar on those rows.

## Threads

- The reply bar words an old last reply as "N days ago", then months from 30 days and years from 365; a repliers list is only what Slack or a live reply names, so a deleted reply's author stays until Slack sends the parent again · alt: a date after a week.
- A long thread keeps the newest 1000 replies and drops older cached ones · alt: keep them.
- Thread pane width 400, 320 to 720 (derived) · alt: measure Slack.
- Opening another conversation closes the thread or profile pane · alt: keep it open.
- A group DM thread's checkbox reads "Also send to the group" · alt: Slack's wording.
- A whole Threads card opens the thread; an Unreads message click jumps to it · alt: the card does nothing.
- Threads lists unread first then newest, root and newest replies (2 at first, up to 20 as they come); opening marks it read · alt: more replies per card.
- A Threads card has one reply box at a time; leaving the view closes it, the draft stays · alt: keep it open across views.
- A thread the thread pane shows has no box on its card: its line goes to the pane's box · alt: close the pane.
- A card you cannot reply to shows the whole Join or Archived bar · alt: one short line.
- Mention suggestions in a card's box are ranked as for the open conversation · alt: as for the card's channel · cost: core data per card.
- A picture on a Threads card opens alone, with no gallery · alt: a gallery per card.
- A clip on a Threads card goes to the bar when its whole card is out of sight, not the clip alone; "Go to message" opens the thread pane, where the clip goes on · alt: scroll the view back to the card.
- A card's toolbar does not move for the top edge of the list or a stuck chip, as the channel's does · alt: report the cards' rows and place it the same way.
- The menu key and Shift+F10 open the focused message's menu, in every pane; closing it by a key, a pick or a click outside gives the row the focus back. Remind's second menu does not.
- A live `thread_marked` behind the newest reply counts the known replies after it as unread, hidden ones too, but not those no page named · alt: reload the view.

## Composer

- Drafts escape literal markers behind an invisible mark; old drafts load as plain text; unknown elements are kept whole (below) · alt: read old drafts as mrkdwn.
- A draft keeps underline as `\+` around the words, which no earlier draft can hold unread; an older build would show those two characters as text · alt: a blocks column · cost: a migration of the drafts tables.
- Messages are sent as `rich_text` blocks with `client_msg_id` and no `text`, as the web client · alt: mrkdwn text (loses underline, lists, tones).
- One paragraph, quote or code block per line; neighbours join on send; ordered list numbers are worked out · alt: keep blocks one to one.
- Text form: `>` quotes, `•` and `N.` lists; `:name:` is an emoji if standard or lettered · alt: `◦` and `▪` nested bullets.
- An echo matches a pending send by `client_msg_id`, else by text, else the oldest; a send is never silently lost · alt: id only.
- Text and document commands share one send path; the id is made without the `uuid` crate; a failed send keeps both forms.
- Edit opens from cached blocks, else from mrkdwn; an edit event without blocks clears the old ones · alt: keep them.
- A custom emoji is sent without its tone; a mention, emoji or unknown element counts as one character.
- Received rich text drops Slack's read-only style flags and keeps unknown elements whole.
- A standard emoji is a glyph pill, a custom one a `:name:` pill; unsupported elements show as pills of their own words in brackets (a date as its words, without brackets), else `[unsupported]`, and survive an edit · alt: insert text; drop them.
- A draft keeps an element the box does not edit (a date, an unknown block) as its JSON in an `<!element|…>` or `<!block|…>` token, so a restart and a returned message give it back; an older build would show the token as text · alt: a column beside the text · cost: a schema change.
- A composer has no lost-element check: a date pill the user cuts and pastes, or joins into a code line, is sent as its words · alt: the edit box's check on Send · cost: a held state per composer.
- Enter in a list or quote is a new line; Shift+Enter starts a paragraph; list keys are Rune's · alt: send from lists.
- Cmd+Shift+F reads only plain runs as markdown · alt: the whole field, losing marks and pills.
- The link dialog adds `https://`, locks its text over a pill; typing after a link leaves the link · alt: save as typed.
- Pasting an address over a selection links it; HTML paste keeps marks and lists; typed markdown converts only when typing closes a pair · alt: paste plain text.
- `@` lists members, groups, broadcasts, known people, then search hits, at most 25; core holds data, the app holds list state.
- A person found remotely is cached like any user · alt: keep in memory only.
- `:` puts your three quick reaction emoji first · alt: the whole frequency list.
- `#` lists sidebar channels and those the browser loaded; nothing is fetched · alt: edge channel search.
- Esc keeps a list closed for that trigger; `@` queries stop at 24 characters; a miss closes the list but search can reopen it · alt: no cap.
- User groups load at each sync · alt: on the first `@`.
- `preferred_skin_tone` 1 is the default yellow · alt: 1 is light.
- Autocomplete popover is a fixed 480 (512 for `/`), follows text edits not caret moves; `@` and `/` buttons add a space first; `/` shows a key help bar.
- Composer code, quote and code block look differs from Slack (no borders, 3 px bar, code colour) · alt: none without a Rune change.
- Drafts save 400 ms after the last edit and at quit (3 s wait); a send moves the text from the draft to the outbox (it stays a draft when that cannot be written); without a session each edit writes at once.
- A busy core at quit: drafts, and messages it has not taken yet, are written as drafts through a second SQLite connection (not possible before the cache path is known).
- A failed send's text is added after what you typed since, never over it · alt: ask.
- Cmd+Z in the empty box deletes the message sent in the last 15 s and gives its text back, with no question (Slack asks, until told not to) · alt: ask once · cost: a dialog and a preference.
- Messages with files, GIFs, snippets or recordings cannot be taken back that way, nor a retried message or the first one of the New message pane; any other send from the box, or leaving the conversation, ends it · alt: offer them · cost: the files would have to come back too.
- The text comes back only once Slack has deleted the message. Quit before its answer, and the text is a draft at the next start even if the message stayed · alt: risk losing it.
- When Slack's answer to that delete is lost, the app looks whether the message is still there, for up to 30 s of connected time, the last time after 20 s. Then it stops: a message found gone later counts as deleted by someone, and no text comes back. If it was never settled, the text is a draft at the next start, even if the message stayed · alt: drop the text, risking it when Slack did delete the message.
- An open edit is kept over a quit; with more than one in a channel, the last one typed in reopens and the others wait until their edit is started again · alt: list them under Drafts.
- A reply also sent to the channel is taken back from both, and "Also send to channel" is off again · alt: tick it again.
- The confirm before `@channel`, `@everyone`, `@here` covers composer sends only; scheduling needs it before it is switched on.
- People loaded in channel details rank first in `@` · alt: posters only.
- Built-in slash commands (`/me`, `/shrug`, `/away`, `/status`, `/dnd` up to 24 h, `/mute`, `/leave`, `/invite`, `/topic`) run here; a bad use shows `Usage:` without a call.
- Command replies are gone after a restart; error texts are our own sentences.
- An unlisted command runs under its typed name; only those wait 30 s before "unknown".
- `/away` shows at once and reverts on refusal; others show nothing on success; `/mute` shares the mute writer.
- Ephemeral messages draw as normal rows with "Dismiss message" on its own line; dismiss is immediate.
- `/status` opens the Set status modal · alt: a command result channel.
- The Dismiss gap is 8 px, unmeasured.
- Sending in an archived channel is refused with "This conversation is not available." and keeps the text, files or recording · alt: only hide the composer, as Slack. Slash commands that write to it too; `/mute` still works.

## Shortcuts

- Cmd+Shift+J opens the downloads folder in the system's file manager · alt: a list of downloads as Slack's · cost: a new view and stored history.
- F1 opens the shortcut list, as there are no help pages · alt: open Slack's or a GitHub page.
- Shift+Page Up goes to the first loaded message of the day before, Shift+Page Down of the day after; with no such day, to the first or newest loaded one · alt: first stop at the top of the own day · cost: one condition.
- Page Up and Down move the focus by one less than the messages in sight · alt: scroll a page and focus what shows.
- Left in a thread that covers the channel (a narrow window) closes it, so the focused message shows · alt: do nothing there.
- Ctrl+W, Ctrl+Q and full screen do nothing behind an open dialog, as the other window keys · alt: act anyway, as macOS's Cmd+W and Cmd+Q do.
- Ctrl+Shift and the number keys 1 to 5 and 0 (by place) show rail views on Windows and Linux, unless the symbol typed has a shortcut (Swiss `+` and `=` zoom in); a key with no known place keeps zoom reset for 0.
- Ctrl+W on Windows and Linux does what the window's close button does (keep running, or quit).
- X clears an item in Activity, beside C.
- Cmd+Shift+H runs the Undo of the notice shown. In Slack it is the huddle key, which this app does not have · alt: another chord · cost: one table row, and it has to move if huddles are built.
- Not taken from Slack's list: huddles, canvas, resizing the sidebar with arrows; Ctrl+Shift+K stays Direct messages, not compose.

## Conversation windows

- Windows are not restored after a restart, and their place and size are not remembered: each opens 800 by 720 points, a step off the main one · alt: restore them; per conversation.
- A window has the header, messages, composer and thread. Profiles, groups, details, search, Preferences and app dialogs show in the main window, which comes forward · alt: draw them in place.
- A link to another conversation, or a jump from "Files and links", goes to the main window · alt: a window per link.
- Cmd or Ctrl click on a conversation already in a window brings it forward · alt: a second one. A channel mention has no such click · alt: as a link in a browser.
- A notification stays away when the window in front shows the conversation, also scrolled up · alt: only at its latest messages.
- The notification sound also plays with the app in front, as before · alt: silent then.
- Coming back to a window does not end "Mark unread", only opening the conversation again does · alt: focus ends it.
- A clip's bar is in the window it was started in, and closing that window stops it · alt: move it to the main one.
- The quit question is in the main window, also when only others are open · alt: in the window in front.
- A thread's own window has no channel and no close button for the thread; a link there to anything else goes to the main window · alt: the channel beside it, hidden until asked.
- A thread window whose first message is deleted elsewhere may stay open and empty until closed · alt: close it, or say why.
- Closing a window with a form, a forward note or a schedule open drops what is in it, as Cancel does (a snippet's text is kept) · alt: ask first.
- While a snippet is being sent, the dialog for the same box in another window can be written in but not sent · alt: send several at once.

## Sending files and GIFs

- One upload flow (`files.getUploadURLExternal`), one send at a time per composer · alt: the web client's flow; a send queue · cost: a second flow or a queue.
- The upload POST sends raw bytes without cookie or token; it fails after 60 s without progress, not on a total time limit · alt: a timeout by size.
- Up to 10 files of 1 GB each; a pasted image is "Pasted image <date>.png" · alt: other names.
- A failed upload keeps the tile and toasts at once and again when a send stops on it · alt: toast on send only.
- Core names pasted bytes · alt: the app names them.
- One bad file refuses the whole drop, with a toast · alt: add the good ones.
- Removing every file while a send waits sends the text alone; Remove is ignored while completing.
- The sent message shows from the answer; unfinished files are refetched after 7.5, 15 and 30 s · alt: `files.info` each.
- Upload progress publishes at most every 100 ms through one pending strip per composer.
- Upload strip, profile, status modal and bookmark sizes are plain px at 100%, not zoom units `z`.
- Cmd+O attaches to the composer focused when pressed; dropping shows a tinted overlay; New message accepts files.
- A paste with files ignores the image beside them · alt: attach both.
- A failed tile is outlined red with Retry; file cards are coloured by type; only pictures keep the "!" mark.
- Tiles sit between the text and the bottom row · alt: above the text.

## Scheduling (off until #69) and Later

- Once on: the send chevron works with text and no files, not in New message; 24-hour clock · alt: AM/PM.
- Later today is Mon to Fri, Tomorrow Mon to Thu, so Mondays get both · alt: Slack's literal rules (Tue to Fri).
- "This week" ends Friday night, or Sunday on a weekend · alt: Slack's unknown rule.
- Custom date accepts ISO, day-first and words; a passed date without a year is next year; a time in a clock gap is refused · alt: month first.
- Dialogs default to tomorrow 9:00 (reminder: an hour ahead), show the time zone, check live; Cancel keeps the text.
- Times are a list of quarter hours (no typing; the list opens at the chosen time, as Slack's does); dates list 14 days plus "Other date…"; rows are one label · alt: a calendar, typed times · cost: a popover or a time parser.
- The list is soonest first with "Today at", "Tomorrow at", weekday or "Dec 24th at" (no year) · alt: newest first.
- Scheduling clears the text only if unchanged and deletes the stored draft.
- Send now posts directly and hands the text back on failure · alt: the normal failed row.
- Reschedule reuses the modal; Delete asks first, Send now does not; no Edit among the old hover actions · alt: confirm Send now.
- "N scheduled messages · See all" sits above channel composers (not threads); Scheduled is a sidebar top row with a count.
- A scheduled row shows you as author, then "in #channel" or "to person" · alt: the destination's avatar.
- A scheduled reply's thread is stored locally (Slack omits it); one made elsewhere still posts top level · alt: disable actions for unknown threads.
- An unknown thread refuses the edit and disables Edit, Reschedule and Send now · alt: read the thread · cost: a new web-only read.
- (superseded in part 2026-12-26: the time is a preference) Remind me offers 20 minutes, 1 hour, 3 hours, tomorrow 9:00, next week; it only sets the due date · alt: Slack's times with clock labels.
- Remind me on an unsaved message saves it; Save on a completed item reopens it; Complete has Undo.
- Due labels follow your clock setting and tick each minute while shown.
- A Later item shows conversation, due label (red when overdue), author and two lines; hover has Complete, Remind me, Remove · alt: a More menu.
- A Later item's hover buttons are 24 pt and sit high in the corner, so a click in the middle of a short row opens it · alt: full size buttons · cost: that click completes the item.
- Later and star lists that cross a local change are reread, so another client's change can lag a minute · alt: merge.
- Live `saved_*` and `star_*` events only trigger a reread, at most one a minute · alt: apply their fields.
- The app, not core, refuses an out-of-range reminder time.

## Unreads, Activity and DMs views

- (superseded in part 2026-12-26: sort and filter, see "Unreads sort and filter") Unreads: mentions first then sidebar order, 20 messages a group, 25 groups, Esc marks a group, Undo for 10 s · alt: Slack's sort options.
- Mark all read empties Unreads at once; Undo brings the groups back · alt: leave them until reopened.
- Unreads starts focused on the first group; Esc marks and moves on; folds reset on open · alt: no initial focus.
- Views load with message-shaped placeholders · alt: sidebar-style bars.
- Activity's C only marks read and hides until the next run (no clear call found) · alt: C marks read only.
- Activity starts focused on the first item (Up, Down, R, C, Enter); a filter change resets scroll and focus; keys need an empty, unfocused composer.
- The Activity badge counts unread in the newest 30 and reloads 2 s after a live mention or reaction, at most each 10 s; older loaded items stay · alt: page to the end.
- The rail badge shows while Activity is open · alt: hide it.
- Activity items without bodies still show; a failed clear brings the item back unread.
- DM times read time, "Yesterday", weekday, "Nov 29" · alt: full stamps.
- Activity shows a custom reaction emoji as `:name:` · alt: draw the picture.
- Later and Activity rows are cached per item and rebuilt when the message changes · alt: a body revision.
- Activity's "VIP" check sits in the All tab's filter menu · alt: on every tab.
- VIP mentions are remembered until quit; a thread reply mention alone does not count · alt: store; count replies.

## Search

- Cmd+G opens search, Cmd+F prefills `in:#channel`; Esc closes the list, clears, leaves · alt: another Esc ladder.
- `from:` and `in:@` match people already in memory, else go as typed · alt: every cached user.
- `during:<month>` without a year means the latest such month; negated dates stay words · alt: strictly past months.
- Highlights match words in the shown text, not inside link addresses or ids · alt: a parser offset map.
- A result outside the sidebar is labelled from the match; a failed search shows "Couldn't search. Try again." · alt: `conversations.info`.
- Result stamps read "Dec 14th at 16:28" in your clock · alt: "Today", "Yesterday".
- A result click jumps and closes search, keeping the text · alt: clear it.
- Sort is shared by Messages and Files, resets on close, and offers Oldest · alt: per tab, remembered.
- Date chip: Today, Yesterday, 7 or 30 days, 3 months, On, Before, After; written as real dates · alt: keep the preset.
- Has: Link, File, Reaction, Pin, In a thread; on Files only shown when set · alt: always.
- Chip and sort changes are not kept in recent searches · alt: keep them.
- From lists no bots (typing works) and In no group DMs · alt: list bots.
- No file type filter, "Only my channels" or "Exclude automations": no syntax, and local filtering breaks totals.
- A retry that finds a filtered person renamed restarts both tabs · alt: keep the loaded tab.
- Closed: a filter name that meant nobody when asked stays so for that search, also on a tab opened after a rename, until a chip change or the query sent again. Both tabs ask for the same people: looking again on a later tab would make Files and Messages disagree, restarting the loaded tab throws away what is read, and telling a rename from a user loaded later needs new state · alt: pins per tab · cost: state per tab.
- Channels left out of search are kept on this computer per workspace, not read from or written to the account · alt: `search_exclude_channels` · cost: an unprobed web-only preference.
- They hide loaded messages and files only, a file only when every known place is left out; tab counts stay Slack's totals · alt: also filter Channels and "Files and links".
- Files with no known place (all of them in the default order) stay, and the Files tab says some may be from left out channels · alt: ask where each was shared · cost: a request per file.
- With an `in:` nothing is hidden, as every result comes from the channels it names; "Show" lasts while the query text is the same · alt: always hide; remember it.
- A page that shows nothing new waits for "Load more" · alt: fetch on until a result shows · cost: every page of a large search.
- Only joined channels are offered to leave out, at most 8 matches · alt: every channel.
- Scheduling `+:emoji:` alone schedules it as text · alt: refuse it.
- After a listed file is deleted, Files search asks the last two or more pages again so no result is skipped, a few extra requests per delete · alt: skip at most one result.

## Jump

- A jump loads 25 before and after and tints the row yellow for 2 s, then fades · alt: no flash.
- A jump switches at once with no rows; on failure the cached latest page shows · alt: keep the old view.
- A reply jump centres the parent and flashes the reply in the thread.
- A conversation not in the sidebar is named from the search match and never joins it · alt: `conversations.info`.
- While newer pages exist: the list does not stick to the end, loads within 400 px, live messages wait, Esc reads to what is loaded · alt: refreshes end the jump.
- Centring relies on Rune's scroll, under 1 px off · alt: our own correction.
- Cmd+J centres the "New" divider unless visible, with no flash · alt: top align.

## Files, media and downloads

- Media requests send only the `d` cookie, to an allowlist, any `*.slack.com` host included · alt: also the token; only your team's hosts.
- Outside image URLs go through Slack's proxy except `files.slack.com`; `http` Slack hosts are upgraded; Slack URLs lose the `t` token · alt: keep Slack hosts direct.
- File and avatar URLs are stored without the token; group DM rows have no avatar.
- Previews at most 360 x 360, file cards 288 x 60, custom emoji 22 px in text and 16 px in reactions (derived) · alt: measure Slack.
- Downloads stream to a part file, 1 GB cap, removed on failure, an HTML answer is an error · alt: no cap.
- The demo downloads to ~/Downloads only when run by a person · alt: always disabled.
- Windows downloads get no Mark of the Web · alt: write it.
- Media is cached per workspace (300 MB each), deleted on sign-out; old shared files are deleted once at launch.
- Each workspace has its own decoded image budget · alt: one shared.
- A failed media load is retried after an interval; the app remembers failures for the `:name:` fallback; a media key is "Loading" from the ask.
- 64 MB decoded image budget counting every frame; GIFs over 4 MB stream · alt: first frame only for emoji (no animation).
- 16 MB of encoded bytes in memory beside a disk cache, 64 MB without one; scroll target within 10% of a plain channel · alt: other budgets.
- Files rows: type tile (no thumbnails), name, sharer, first place, date; a press opens a picture, browser or download · alt: thumbnails · cost: a fetch per row.
- Files opens in the message pane beside Home · alt: its own sidebar column as Slack.
- "Files and links" replaces messages and the box, per window, not saved · alt: a side pane.
- Files and links are one list, newest first; one row per web link per message · alt: a sub filter, unfurl titles.
- A press opens; other actions on hover, disabled when they cannot work.
- Jump uses the file's shares or `files.info`; Share posts the link and relies on the unfurl · alt: `files.share`.
- One type and one person filter, not saved; 50 per page, loading near the end.
- Empty states: "No files yet", "No files or links in this conversation yet", "No files match".
- Text files up to 1 MB show (HTML as source), 5 lines then 100, no syntax colours · alt: higher limit, colours · cost: a large crate.
- PDFs: macOS only, 50 MB, sandboxed child process or nothing · alt: all platforms · cost: a PDF library to ship.
- Snippets: text kept in memory per box, Tab types a tab, never resent by itself, none in New message · alt: keep over restart.
- In a very narrow file card the icon tile hides so name and info fit · alt: cut the name.

## Forward, links, pins and bookmarks

- Forward targets match Cmd+K, five shown; Enter picks, Enter in the note forwards · alt: a scroll list.
- Where forwarding is refused, note and link are posted as a plain message · alt: only for an unknown method.
- Quick reactions come from Slack's frequency list, read once per sync · alt: on every menu open.
- Copy link is built in the app from the workspace address, with its toast from core · alt: a core command.
- The forward preview is author, text, "Posted in" and date, below the note · alt: nested as maybe Slack.
- The forward lock icon is 0.8 of the tile · alt: bolder #.
- Pins and bookmarks load once per channel per run, DMs too, failing quietly · alt: channels only.
- File pins are ignored; a pin whose message is not loaded cannot be toggled; Later and Activity show plain "Pinned".
- Pins popover: closes on Esc, outside press, jump or switch, reloads on open, fixed row heights.
- Popover rows show the first paragraph only; the two header rules stay separate drawings.
- Add bookmark closes on success; a link must start with http:// or https:// · alt: add https://.
- Folders show as chips without links, linkless chips stay disabled · alt: a folder menu.
- The add form has URL and an optional Name.
- Bookmark events are fetched once, 500 ms after the first.
- Bookmarks "More" shows file or link marks, not favicons · alt: fetch icons.
- Bookmark folders get no emoji change; their links say "Move up" and "Move down".

## Channels: browse, create, details

- The browser loads up to 15 pages (30 with archived), filters locally and says when the list is partial · alt: edge channel search; a Retry.
- No "Recommended" sort, opens A to Z, archived only under Archived · alt: none known.
- A browser row shows topic, else purpose · alt: purpose first.
- A press on a browser or search row of a channel you are not in opens a preview; only Join joins · alt: the press joins.
- A public channel missing from your list shows the Join bar until Slack says you are in it · alt: the message box until Slack says you are not. A jump to one whose name is not known yet shows an empty card until Slack names it, and the box if Slack cannot say · alt for that card: loading text.
- The browser stays open until the channel a row opens shows, and closing it drops the lookup · alt: close at once, with no box focused meanwhile.
- Back and Forward look a preview up again, so offline they toast and stay; a channel only reached by a jump from search is still skipped once left · alt: keep its record.
- A search message hit in a channel you are not in shows the message box until Slack says you are not a member · alt: ask before the jump · cost: a failed or overtaken `conversations.info` then loses the jump.
- Browser modal is 640 wide at a fixed height, selection swaps instantly under hover · alt: height by content.
- A public channel is left at once (a private one asks first); leaving from the browser keeps it open; DMs are closed, not left.
- Create channel: lowercased with `-` as you type, Unicode letters kept, a "Make private" checkbox, no invite step · alt: Slack's multi-step flow.
- The create form closes on success; opening it from the browser closes the browser.
- Integrations has no fallback beyond the edge list · alt: no tab.
- Remove from channel: admins, the creator, members of private channels · alt: always offer.
- Rename checks locally and shows Slack's refusal; no live server check.
- Admin status is read at each sync, not cached.
- Channel facts are in memory and refetched on open or topic change · alt: cache in SQLite.
- Without `permissions.info`, creator and admins may rename and archive · alt: trust Slack only.
- Channel settings have no Message history section.
- Members load on their tab (50 pages); changes show at once and revert with a toast.
- Posting permissions are everyone or admins (no named people); only admins are offered "Change to private".
- Details header has Star and bell only; notification radios All, Mentions, Mute and hide · alt: a fourth row.
- A DM's About has local time and View full profile, no topic · alt: a topic row.
- Edit dialogs stack over details; details are 580 wide at a fixed height.
- Add people searches cached users only · alt: edge search.

## New message

- People search needs a query, leaves you out, ranks prefix first, 20 at most · alt: recent DMs on a blank query.
- An existing DM opens without a call; a new group DM syncs first; over 8 people toasts.
- The pane is not modal and drops its draft when left; a send shows "Sending" and a refused one is kept until Esc · alt: keep a draft per pane · cost: a stored draft.
- People and text of a Send whose conversation had not opened at quit are back in the pane at the next start, and nothing is sent. They are forgotten once the pane is emptied, closed or sent · alt: keep every New message draft · cost: a list of them.
- Send needs a chip; Enter in To picks or opens; the list stops at 8 people.
- The emoji button is disabled there · alt: make the picker write into it.

## Emoji

- Picker: tabs per group, "Frequently used" then Custom first, hovered name in the footer, instant tab jump by fixed heights.
- Send sound: the Pop tone. Text plays at the press; files, clips, snippets, `/me` and forwards once Slack took them. "Mute all sounds from Slack" silences it; a scheduled message sent now does not play.
- Frequently used: uses here plus Slack's list weighing 30 at the top and one less per place; 100 names kept; commands the server runs and edits are not counted (`/shrug` posts a message from here, so it counts) · alt: Slack's own frecency.
- Names: lowercase letters, digits, `_`, `-`, up to 100 · alt: Slack's rule once recorded.
- Pictures over 128 KB or 50 frames are refused · alt: shrink them · cost: an image resize.
- Alias shares the dialog; no name from the file; closing returns to the picker.

## Profiles, status and availability

- Names refresh by `user_change` (cached users only) and one refetch per run, one at a time, no retry · alt: a 24 h TTL · cost: a schema bump.
- Message opens the DM and closes the card; the card fetches the person at most once a run · alt: refetch after 10 minutes.
- Local time ticks each minute in 24 h; status "until" uses the person's zone · alt: yours.
- The card opens to the right, photo full width; it shows status, local time, presence (email and phone are in the full profile).
- The avatar menu shows Update your status, or the status above "Clear status".
- Rows carry the author id to open profiles.
- Status modal: opens with the current status, 100 characters, no counter, presets while empty.
- Disabled primary buttons are grey; the status modal names the workspace.
- The profile card has no huddle or more button · alt: drawn disabled.
- Editing a timed status keeps its end preselected · alt: Don't clear.
- Status day rules use your Slack time zone · alt: the computer's.
- Text without an emoji gets `:speech_balloon:`; a failed set restores the old status and toasts.
- Statuses expire on one timer; partial events merge only what they send.
- An unknown status emoji draws as `:name:` · alt: a speech balloon.
- Clearing a status in another client leaves the pause running · alt: end it too.
- Three recent statuses, stored with "Don't clear", no remove button · alt: Slack's own list.
- Hovering a status emoji shows a plain tooltip · alt: Slack's card.
- `/status` never pauses notifications.
- Status emoji are not shown in Later, Cmd+K, forward and other pickers · alt: everywhere.
- Esc closes the full profile (before marking read); setting a status or switching workspace keeps it.
- A changed edit form survives its profile closing · alt: keep the dialog up.
- A name in the pinned list opens the card over the list.
- The profile card has a "VIP" button, or a "VIP" tag where it cannot change · alt: a star by the name.
- Presence is followed for yourself and open DMs (500 at most), shown on DM rows, header, search and rail avatar only; away is a ring · alt: on message avatars.
- The notice above a DM's box shows one line: away, else paused, else a status with an end · alt: all that apply.
- Away is the palm tree, thermometer or no entry emoji; without a text it says "Vacationing", "Out sick" or "Out of office" · alt: only what the person wrote.
- Of a pause and a schedule that both hold, the notice names the later end; a read that fails shows no pause and is tried again at the next connection.
- The notice has no "Notify anyway", no close button, and none in threads or group DMs · alt: Slack's button · cost: an undocumented write.
- A notice is read out once per opening of the DM, when the DM is on screen, also with "Announce new messages" off; new words for the same pause or status are not · alt: follow that switch.
- Typing lines expire after 6 s; unknown people are "Someone".

## Notifications

- A notification click opens the channel then the thread; a redelivered message does not notify twice; unbundled builds may drop posts.
- With several workspaces the body starts with the workspace name · alt: a subtitle · cost: a `rune-notify` change.
- "Always allow notifications from VIPs" is on, kept here per workspace · alt: off, or Slack's pref.
- A bot message with neither text nor file is not announced · alt: read its blocks.
- Channel level writes also set mobile (`sync`) · alt: desktop only.
- Not when the channel has its own mobile level (`sync=false`) · alt: always sync.
- "Mute all sounds" turns the system sound off; no sound choice · alt: bundled sounds.
- Your user groups come from `usergroups.list` · alt: `usergroups.membership`.
- Prefs are read with the quick reaction call at each sync.
- A temporary mute shows on the bell only; the row does not dim · alt: dim it.
- Keywords match whole words, any case, in plain text only, not links or code · alt: everywhere.
- Pause rows: 30 min, 1 h, 2 h, until tomorrow, until next week, custom · alt: Slack's live list.
- The schedule is applied per calendar day in your Slack zone; `dnd.info`'s window counts only until it is read · alt: trust Slack's window.
- Defaults before Slack's is read: off, 22:00 to 08:00, half hour steps; custom days are kept.
- `/dnd` shows errors in the channel, menu actions toast; the zzz badge follows the schedule by the minute.
- Bell rows have no description and use a check, not a radio.
- No Advanced modal behind the bell; the schedule has an "Any time" option that turns it off.
- Bell glyphs: plain, `@` ring, slash · alt: Slack's exact art.

## Settings, look and accessibility

- Preferences is an in-window modal; theme hex fields take six digits and apply live; 12 swatches · alt: a second window.
- `settings.json` falls back to defaults when corrupt and drops failed writes silently · alt: show an error.
- Zoom steps 50 to 200% are Chromium's · alt: Slack's.
- Our Reduce motion adds to the system setting, never overrides it · alt: a three way choice.
- Underline links covers websites only · alt: mentions and buttons.
- Increase Contrast raises borders, secondary and coloured text and marks, muted rows and focus rings only · alt: a high contrast theme.
- Sidebar and thread are VoiceOver "regions" (Rune fixes the role) · alt: patch Rune.

## Screen reader, keyboard and contrast

- The focused message is marked by a 3 pt bar and the hover fill · alt: a full ring · cost: the list clips it, so an inset.
- Suggestion counts are always announced, the emoji picker's only while searching · alt: a setting, or no counts · cost: one condition.
- In the emoji picker the arrows now move an active cell; Left and Right move the text caret until a cell is active · alt: Left and Right always move cells.
- The first Up or Down there starts at the first cell on screen · alt: the first cell of the grid.
- Focus rings: blue on the pane and popups, white or dark on the rail, sidebar and selected rows, inside the row in the sidebar, 2 pt off filled buttons · alt: the system ring · cost: it is under 3:1 on several of these.
- Colours changed to read: muted rows (per theme), the star, the composer border, light inline code, danger text, mention text and the dark selected row · alt: Slack's values · cost: the contrast table test fails.
- A message being sent is drawn at 0.93 opacity, not 0.5, and gets a "Sending…" mark after 1 s; a screen reader is told "sending" at once · alt: Slack's 0.5; the mark at once.
- Tinted rows: saved and pinned rows have a weaker hover (darker in dark), the dark jump tint is amber, and a hovered row under the tint gets darker in dark and paler in light · alt: Slack's shades · cost: the contrast table test fails.
- A picked row of a multi-select list is read with ", chosen" after its name · alt: the selected state, which here means the row Enter takes.
- A list's count is not said while its search is still out · alt: say the old rows' count too.
- A green presence dot under 3:1 on a preset's rail is drawn lighter or darker · alt: one green everywhere.
- A custom theme's dot is corrected when drawn and the typed value stays · alt: draw it as typed.
- Message row actions are on every drawn row only while a screen reader is active, else on the focused row · alt: always on every row · cost: closures per drawn row.
- A message is read as author, time, text (cut at 300 with "message continues"), then file names, "sending" or "not sent", "edited", "pinned", "saved for later", reactions with counts and the reply count · alt: states before the text.
- The message list and a thread are feeds named after their conversation, with each message an article; the sidebar is a list · alt: lists everywhere.
- A rail item's tile and caption are one button and one Tab stop · alt: the caption as a second target for a reader.
- The sidebar and the rail are one Tab stop each, the arrows move in them · alt: a stop per row · cost: many Tabs to get past.
- A notice with Undo stays 20 s · alt: 5 s as any other notice.
- With an accessibility client on (also a window manager or password tool) a notice with a button stays 60 s, longer while hovered or focused · alt: until it is replaced · cost: it never leaves for people without a reader.
- A dialog opened by keyboard gives the focus back to its control, one opened by mouse to the message box · alt: always the box.
- A window too low for its chrome folds the formatting strip, then the tabs and bookmarks · alt: keep them and shrink the messages.
- `slack-core` is built at opt-level 2 in dev, to keep the accessibility audit fast · alt: 0 · cost: more CPU in every test run.
- The arrows pan a zoomed picture or PDF page; at fit, Left and Right go to the previous or next file or page; the side buttons always step · alt: pan with a modifier, so the arrows always step.
- The accessibility audit test keeps a list of accepted findings. Lasting ones: a text field is smaller than the box drawn round it, Rune's 6 pt pane grips (the keys step them too), an option the arrows reach while the field keeps the keys, and a custom emoji's picture reading :name: while its control says the name · alt: patch Rune or grow the fields · cost: every field, or a Rune change.
- On a PDF, Page Up and Page Down turn the page also while the zoom slider has the focus · alt: a larger zoom step there, as on a picture.
- F6 from the sidebar, and Shift+F6 from the message box, land on a message, not the header (Tab reaches it after the sidebar) · alt: the header · cost: one line.
- In the sidebar and the rail a letter on a focused row jumps to the next row starting with it · alt: letters do nothing.
- A sidebar row or rail item left focused by a click gives Up, Down, Enter and Space to the view beside it, as before; one reached by keyboard keeps them · alt: the clicked row keeps them too.
- The DMs, Activity and Later lists are one Tab stop each, the arrows move in them; Files keeps a Tab stop per row · alt: one stop there too · cost: a focus group on its list.
- A dialog that opens with nothing to use yet (a group still loading) starts on its title, not on its X · alt: on the X, where Enter closes it.
- Where a bar stands in the box's place, F6, Shift+Tab, Esc and Down from a message (Tab too on a run of join lines, and Left from a thread whose first message is not loaded) land on its first button (Join, Unarchive, else Close channel), and stay on the message while a join or unarchive runs. What would give the focus back to the box (a closed dialog, thread or search, a deleted message) gives it to that button · alt: Esc and Down stay on the message, so Enter cannot join by surprise.

## Sign-in and workspaces

- All workspace tiles are stacked on the rail with "+" under them · alt: one expandable switcher.
- The active tile has no badge; others show a dot or a red count, capped "99+".
- The active tile opens a menu with Sign out; rail keys are dead under a modal · alt: a context menu.
- A failed Keychain delete still signs out, so the session returns at next launch · alt: revoke at Slack (also ends the browser session).
- "Sign in again" runs the same helper as "+" and adds every team it returns · alt: per team.
- A failed sign-in shows one sentence in a red banner · alt: detail text.
- Each core reads its own secret; after a sign-out it ignores commands.
- Team icons are cached; without a large one, initials.

## Platforms, packaging and updates

- The DMG is for the build machine's architecture only · alt: universal · cost: double build time.
- No MSI, Flatpak or Windows exe icon; release builds are uncached, with SHA256SUMS · alt: real installers · cost: work per platform.
- The update notice is a banner below offline and errors · alt: a global bar.
- macOS login start opens a window · alt: a LaunchAgent · cost: a second mechanism.
- A login switch waiting for system approval is disabled.
- A moved portable Windows or Linux copy shows login start on but does not start · alt: check the path · cost: a Rune change.
- A second `--background` launch brings the window forward.
- A missing download folder is remembered · alt: forget it.
- CI runs the full gate, no GPU skip switch, 60 min limit · alt: stop at first failure.

## Sync, data and performance

- Gateway event shapes come from public docs, partly confirmed live; connected means `hello` arrived.
- "Connecting to Slack" shows after 3 s offline.
- Read events from other clients apply as they are, older cursors too · alt: only with an unread count.
- Unsent read marks live in memory. A quit sends the ones due and waits up to half a second for Slack; offline or later than that they are lost · alt: persist · cost: a table and replay.
- A sync keeps local marks made during the fetch and still raises queued ones if the store write fails.
- A stale fetch never overwrites a locally changed read state (record cleared past 1024 channels) · alt: forward-only, breaks Mark unread.
- A failed sync reruns only if asked again meanwhile · alt: retry with backoff.
- A rate limited read mark waits the full `Retry-After` · alt: retry early.
- A rate limited catch-up retries once, then gives up quietly · alt: show offline.
- After a rate limit every call of that method waits, up to 60 s, then they go one at a time. A longer wait fails at once and is remembered for at most 1 h.
- Opening Unreads can cost 25 history calls, DM previews 30, the browser 15 · alt: lazy loads.
- Recent conversations (50) and searches (10) survive a cache reset · alt: start empty.
- Mutes survive a sync race; new or closed group DMs trigger a sync; a closed DM hides until listed open.
- `pinned_to` is not optional; bookmarks sort by rank with folder children kept.
- Rows rebuild on any change to their message, with no content counter.
- Edge search sends no `default_workspace`; the scope id is enterprise, else team (shapes unprobed).
- A non-Slack edge host or odd scope id is refused.
- Scheduled blocks keep Slack's derived text; member lists use Slack's page of 100 · alt: 200.
- Small fixes: a 120 s grace window in memory (#47); list borders matched by order (#57).
- Rune's element pool growth is bounded in headless runs; a real window at rest is not measured.
- Rune warns once in debug builds about a growth stack with an element after it (the room for the composer); only Rune can solve it (#127).
- Rune fe9b5cfd (dev, 2026-12-23) was read and the bump not taken: debug builds panic when a thread opens (`clean span own mismatch`, rune-runtime-paint `keep_scan.rs`, virtual list), and six app tests fail beyond that (older-page loading, image keep, clip preview, three fold motion tests) · alt: retry with a newer rev (#127).

## App messages and dialogs

- While one use is in flight the message's controls are disabled, a pressed button for up to 5 s · alt: free at Slack's ok (double presses).
- A failed use restores the old choice and toasts, no retry button.
- A multi select sends once, when its menu closes · alt: at each pick.
- A link button only opens its link · alt: also tell the app.
- People menus leave out bots; conversation menus list no one without a DM and keep shared channels · alt: Slack's full lists.
- A date or time sends at the pick, a date-time at "Set".
- A rate limited slash command fails and returns the draft, never resent.
- Esc and Back close one dialog, the x the whole stack; a click outside does nothing; closing a filled form asks nothing.
- Focus goes to the first field or error; Return submits a one-line field, Cmd+Return a long one; arrows do not choose radios.
- Optional fields can be cleared (x or "Clear"), which the approved pictures lack.
- Dialog links open in the browser and mentions are plain.
- Footer spacing is 9 pt less than the approved picture.
- Its fields stay 42.5 tall with 16.25 text, as approved; other dialogs have 44 and 15 · alt: the same there.

## Not yet checked on a real account or machine

- Never checked live: `chat.command`, edge `users/search` and `users/list`, `users.prefs.setNotifications`, `permissions.info`. A wrong shape shows an error line or empty list.
- Never checked live: `files.getUploadURLExternal`, `files.share` (file reply also sent to the channel), `chat.deleteAttachment`, `users.profile.set`, `chat.shareMessage`, `pins.list` and `bookmarks.list` items; scheduling calls are refused (#69).
- Never checked live: `dnd.info` with a `user` and `dnd_updated_user`. Without its snooze fields a pause by hand of someone else shows no notice, only their schedule does.
- Unprobed or unclear: `users.channelSections.*` writes, `users.prefs.set`, `messages.list`.
- On a non-Retina display check the 0.5 pt menu separators: 1x snaps drop some.

## Drafts & sent and notification choices defaults

- "Drafts & sent" is a pane like Threads · alt: a side list · cost: a side list layout.
- Send opens the conversation and sends from its message box, so the usual questions come · alt: send from the list · cost: the questions without a pane.
- Scheduled is a tab only where scheduling is on (off everywhere now) · alt: always there · cost: one condition.
- The sounds are four short tones made in code, under the repo's licence · alt: bundled files · cost: files and their licences.
- Our sounds also play during the system's Do not disturb, or with notifications for the app switched off there · alt: stay quiet then · cost: asking each system.
- Choosing "System default" plays nothing · alt: post a test notification · cost: small.
- Hidden text reads "New message from Ada" or "New reply from Ada" · alt: only the name · cost: copy.
- A reply in the open thread on screen is quiet · alt: notify · cost: one condition.
- The drafts tabs are one step in the history · alt: a step per tab · cost: small.
- An archived channel's draft opens but cannot be sent · alt: hide it · cost: one condition. Its thread drafts do not open, and after a restart it may be "Unknown conversation" · alt: keep the names in the cache · cost: a store table.
- A draft that cannot be sent shows its whole text in the list, with "Copy text" · alt: clamp it as the others.
- A message Slack refuses as archived goes back to its box, and at once into the stored draft, so into Drafts, with no failed row, as one refused before sending · alt: keep a failed row, as other failures · cost: the text lives in two places.
- A message that failed, or was on its way at quit, is a failed row in its conversation after a restart, with Retry and Delete, and never sent by itself · alt: send again at start.
- A failed message is also a row in the Drafts tab, marked "Not sent": a press opens its place, which has Retry, and Delete drops it. It counts in the Drafts count and gives its conversation's row the pencil, a thread reply none, as with drafts · alt: Retry in the list; a mark of its own in the sidebar.
- A failed message whose conversation is not known at start becomes a draft of it; with a GIF it stays a failed message, so the GIF is not lost, and can only be read, copied and deleted · alt: put it back in the box, which keeps GIFs now · cost: small.
- A send whose files were going up at quit comes back in its box, text and files, after what is there, and waits for Send · alt: send it by itself.
- A GIF waiting in an archived channel's box is listed in Drafts as "1 GIF". GIFs chosen and files waiting in a box come back after a restart.

## Saved drafts defaults

- "Save as draft" is last in the box's "+" menu, and "2 drafts" shows above a channel or thread box only when it has saved drafts. The New message pane and edit boxes have neither · alt: a button in the toolbar · cost: a crowded narrow box.
- Only the text moves; files, GIFs and recordings stay in the box · alt: saved drafts with files · cost: keeping files per saved draft.
- Opening one, or Edit or Send from the list, first saves the box's text as a draft. Send is off while files wait in that box.
- A refused swap drops a Send from the list that waits for its box: nothing goes out and the saved draft stays · alt: send it all the same · cost: a message out that stays listed.
- A saved draft gives no sidebar pencil · alt: mark the row as a draft does · cost: small.
- Slack's desktop app was not compared for any of these.

## System settings defaults

- The system's text size multiplies the zoom, so it scales everything, past the 200% step too; the zoom shown in Preferences stays the chosen step · alt: text only (Rune cannot yet).
- With "differentiate without colour" every link to a website is underlined; the switch in Preferences keeps showing your own choice · alt: show it as on · cost: small.
- "Automatically play animations" follows Reduce Motion (the system's or ours) until you flip it; an old saved "on" counts as never chosen · alt: keep it on.
- A window under 540 view points folds the formatting strip, under 480 also the header tabs and bookmarks; they are then in the header menu (bookmarks as a submenu). Under "Files and links" the tabs stay · alt: fold by the list's measured height · cost: more layout state.

## Slash commands

- `/downloads` opens the downloads folder · alt: Slack's list of downloaded files · cost: a view of its own.
- `/feedback` opens our GitHub issues, not Slack's support · alt: Slack's help page · cost: one line.
- `/browse`, `/create` and `/dm` take only Slack's listed words; anything else gives the text back with the usage. · alt: open the thing and drop the rest.
- `/darkmode` from "follow system" picks the opposite of what shows and stays there · alt: back to "follow system" on the second use.
- A command that opens something also runs with files waiting, which stay · alt: send the text as their comment, as other commands do.
- In the New message pane these run (`/snippet` and `/notifications` say they need a conversation) instead of going out as a message. Those that need no conversation run there (`/status`, `/away`, `/dnd`); `/shrug` goes to the people; the rest, `/me` and unknown ones say why not and the text stays · alt: run none there · cost: small.
- `/notifications` with a thread covering the conversation opens the menu at the thread's box.
- A No to the question of `/archive`, `/remove` or a mention of everyone puts the command back in its box. So does a newer question, or leaving the conversation while one loads or waits.
- `/msg` takes a pill, or `@` or `#` before a typed name. A name two people could mean, or a person search that fails or fills its page, sends nothing · alt: pick from a list · cost: a dialog.
- `/msg` does not ask to invite a mentioned person who is not in the target · alt: ask, as the box does · cost: a second question.
- `/msg` knows a channel only admins post in once its details were loaded; else the message is a failed row.
- `/msg` leaves typed emoticons in its message as typed.
- `/msg` to a channel you are not in, or a person not found, gives the text back with the reason · alt: join it, or open its preview.
- What you type or attach in the New message pane while its `/msg` opens the conversation waits in that conversation's box. When the files cannot go there (over 10, a GIF waiting, still sending), nothing is sent and the pane stays.
- `/remove` with a typed name looks among everyone in the workspace, not only the members; whether they are in the channel is Slack's answer unless the member list is loaded · alt: read all members first · cost: slow in big channels.
- `/leave` leaves without a question, as before · alt: ask.
- `/huddle` and `/create workflow` still go to Slack.
- `/archive` with words after it shows its usage; bare `/rename` and `/description` open the channel details with the form over them.

## Previous and next in the viewer defaults

- The buttons and the count stay with one picture loaded while older ones can still load · alt: hide with one item · cost: the older ones are out of reach.
- A press while another load of the list runs counts as the first of its five pages · alt: not count it · cost: small.
- In "Files and links", Next asks while older files or links can load, so it may stay enabled after the last picture until the list ends · alt: track the files alone · cost: a field.
- After a step the opener's thumbnail shows again in the message (no shared element while stepping) · alt: keep it hidden · cost: a second flag.
- Closing a file list on a picture whose row is out of sight focuses the row that opened the view · alt: scroll to the shown row · cost: the list moves by itself.
- The side buttons read "Previous" and "Next", on a dark disc so they hold their contrast over any picture · alt: no disc · cost: low contrast on light pictures.

- File lists step through pictures only, not videos · alt: videos too · cost: the lists hold no clips.
- One press loads at most 5 pages looking for a picture, then stays put · alt: load until one is found · cost: many requests in a long channel.
- A video you step to does not start by itself · alt: play it.

## Download all defaults

- The button's row keeps its height under the files while hidden, so nothing moves when it shows · alt: overlay the last file · cost: covers its buttons.
- The menu item and the button stay, disabled, once every file is saved · alt: hide them · cost: the menu changes by state.
- A file saved and then removed from disk still counts as saved until a single Open notices, so with all saved the item stays disabled · alt: look at the disk when the menu opens · cost: disk reads in the view.

- Files kept outside Slack (Drive and the like) are left out, and the toast counts only newly saved files · alt: count all · cost: small.

## Files after a quit defaults

- Pasted pictures do not come back; the toast at the next start names them · alt: keep a copy in a folder of their own · cost: files to clean up.
- A file whose size or modified time changed does not come back · alt: attach the new version · cost: you may send what you did not check.
- A quit while Slack is posting the message brings its text back but not its files, since Slack may have them · alt: bring both back · cost: a possible double send.
- The New message pane brings back its files, but its people and text only when its Send was waiting or it had come back already · alt: save them while typing · cost: writes while typing.
- Files that wait in a message box list it in Drafts, also when they were added in this run · alt: only files that came back · cost: a second rule for the list.
- A file that came back waits, with no word on its tile, until its box is opened or a Send; when the channel's details cannot be loaded it waits for the next opening · alt: a "Waiting" label · cost: a state to explain.
- What cannot come back is named after at most 2 seconds; a drive that answers later gets a second toast · alt: one toast when all answered · cost: a hung drive hides the rest.
- Files that come back with no connection fail and wait for Retry · alt: upload once connected · cost: a wait state.

## Name, description and order of files defaults

- A picture with a description is called by it alone in messages, file lists and the large view · alt: the name too everywhere · cost: longer names to listen to.
- A picture takes a description when its type is one the app draws (PNG, JPEG, GIF, WebP), so not HEIC or SVG · alt: every picture type · cost: a wider type table, and what Slack takes is unchecked.
- Name and description can still change while a Send waits for uploads; a changed description then makes it wait longer · alt: lock them at Send · cost: none.
- After a refused share (a reply also sent to the channel) the files can be moved but not edited: Slack has their names · alt: upload them again · cost: the old private files need deleting.
- A new description for a file whose upload failed starts the upload again at once · alt: wait for Retry · cost: one condition.
- A file gone from disk since it was attached fails when its description changes, though its first upload was fine · alt: go back to that upload · cost: a second upload state.
- Edit is a pencil at a file's bottom right, shown with Remove while the pointer or focus is on the file · alt: always shown · cost: covers part of small pictures.
- The description is a one line field, so a long one scrolls sideways · alt: a box of several lines · cost: a new form field.
- A move by drag is not announced; a move by keys is · alt: announce both · cost: small.
- With a file focused, Alt+Left and Right on Windows and Linux move it instead of going back in history · alt: other keys · cost: a second chord to learn.

- A new name is the title Slack shows, the file's own name stays, and an extension left out is added back · alt: rename the file too · cost: a second upload.
- A description changed later in another client is not picked up · alt: fetch it again · cost: more requests.

## Deleting your own file defaults

- A file whose uploader is unknown offers no delete, such as in a message cached before this until it loads again · alt: guess from the message's author · cost: a Delete that Slack refuses.
- A lost connection counts as a refusal: the file comes back with a toast · alt: delete once connected · cost: a kept queue.
- The Sent tab still names a deleted file until it opens again · alt: strip it there too · cost: a second list to filter.
- A file of yours in the search results, which had no row menu, gets a More button and a right-click with "Delete file" alone · alt: the whole row menu of the Files view · cost: more wiring for search rows.
- With no download folder a search row beside the deleted one takes no press, so the focus is not moved to it · alt: make every search row focusable · cost: a focus stop that does nothing.
- With no row beside a deleted file, or none mounted, the focus goes to the Files view's filter field, the search's Files tab or the channel's "Files and links" tab · alt: the search field itself · cost: focusing it opens its suggestions.
- On a failed picture tile Retry sits half way down, so the pencil and ALT keep their places · alt: move the pencil · cost: it jumps when an upload fails.
- A deleted file leaves the line "This file was deleted.", also beside a text; a message left with nothing else keeps its row until Slack removes it · alt: drop the row at once · cost: a row that may come back.

## Sidebar "Active only"

- "Active only" is offered and off: the filter starts at "All conversations" · alt: start on it.
- A channel busy only in threads counts as quiet: the last activity is its newest channel message.
- A muted conversation that is unread but not mentioned can go once quiet: it is not drawn as unread.
- Rows age out at the next update, there is no timer.
- A draft only in a thread does not keep its conversation's row visible · alt: count thread drafts, as the pencil does not either.
- The demo's clock for this stops where its data ends, and its starred quiet group message is in the second workspace.

## Unreads sort and filter

- The filter is by kind (Slack filters by sidebar section). Mentions takes conversations with a mention count.
- "Mark ... Read" under a filter marks what the filter takes, past the 25 too; limited to sections it marks only the conversations shown. Muted conversations without a mention stay.
- Newest and oldest go by the conversation's latest message, unknown ones last.
- Changing sort or filter keeps loaded messages and fetches only new or moved conversations.
- With unread conversations past the loaded ones the view says "More unread messages" with "Show them".

## Copy member names

- It sits in a "..." menu beside the find field.
- It is disabled while the list loads and names are looked up. A person Slack cannot name is left out, and the toast says how many · alt: copy their ids.

## Search suggestions

- The empty search menu is as tall as with in:, from:, before:, after: and has:, the other modifiers scroll · alt: grow in a tall window · cost: the height depends on what the panel may cover.
- The day modifiers offer today, yesterday, a week ago and a month ago. A date typed by hand gets no suggestion.
- `is:saved` shows as "Saved" on the Has chip and is a choice in its menu. `with:` has no chip; "Clear filters" removes it too.
- The Files tab sends `with:` and `is:` as the Messages tab does.
- `during:this week` typed without quotes goes out as typed. Picking the suggestion quotes it.

## Preferences: Up, reminder time, font

- Up starts on editing your last message, the reminder time at 9:00 and the font on the app's.
- With Up on the message list, Shift+Up still focuses the newest message and Cmd+Up still edits.
- The reminder time is set in half hours. A time a daylight saving change skips reminds an hour later.
- The system font is the system's on macOS, Segoe UI on Windows and the first of Cantarell, Ubuntu, Noto Sans and DejaVu Sans on Linux; code keeps its monospace font.

## Preferences: previews off

- Link previews and file and picture previews are two switches, both on at the start · alt: one switch.
- With file previews off an audio clip keeps its player, sound being no preview; a video clip becomes a card.
- "Show pictures and previews" is now "Show pictures unfolded". It stays usable with file previews off, as pictures in app messages still fold.
- The Files view and tab are file lists, not messages, and keep their thumbnails.

## Message times and bot grouping

- A grouped message's time in the avatar column leaves AM or PM off in the 12-hour setting, as Slack does.
- The full date is "Monday, December 14, 2026 at 16:28:05", in English, under the time · alt: above it.
- Messages of one bot group only under one name and picture.

## Replies also sent to the channel

- The quoted parent is one line cut with an ellipsis, in link colour. A parent of files only shows their names. With no parent known, or a deleted one, the line is "replied to a thread" and all of it is the link.
- A screen reader says "replied to a thread: ..." before the reply's text. The thread pane shows no line, as before.
- The demo: a long parent in #random, a parent older than a page further up in #design.

## Message text: quotes, underline, dates

- Copying a quote gives its words without "> ", as copying a code block gives no backticks.
- Underline shows on words and links, not on mentions or emoji.
- Dates say "yesterday", "today" and "tomorrow" in lower case. "ago" counts from when the row was built: it and the day words move on only when the rows are next rebuilt (a change, or the first update of a new day) · alt: a minute timer.
- A rich text date in the edit box shows what messages say of it, else its fallback; with neither a time nor a fallback it stays "[unsupported]" · alt: the plain time or "unknown date" · cost: none.
- A date, or another pill with words of its own, deleted from an edit box saves, also with those words typed by hand, in any order, before or after. The save is still refused while the pill is gone and the words are there from a paste (also one made while the pill was still there), a drop, a redo, a replacement (spellcheck, accessibility) or the pill turned to text (joined into a code line, made a code block), from an undo once any of those happened in that box, and for words of a kept edit reopened after a quit · alt: follow each pill through edits · cost: toolkit work.

## Runs of join and leave lines

- The collapsed row has no avatar, shows its time always and offers no actions, mark unread included · alt: mark unread from its oldest line.
- One person who joined then left reads "ada joined and left" (or "left and joined"); in a longer run they count under the last thing they did. A mixed run does not name the channel.
- The full sentence names up to 20 people per part, then "N others".
- Only the channel's list collapses; the Unreads view shows each line.
- All the names of a run show in a tooltip, on hover and while the row has the message keys' focus. The forced one beats hover tooltips until the focus moves on · alt: a second line in the row · cost: the row grows as the focus passes it.

## A low window's rail

- Workspace tiles shrink to the first one and the add tile, in a low window to the first alone, then the last tabs fold under More, Home never · alt: keep Home, DMs and Activity and scroll the tiles away · cost: none.
- At 200% on a 13 inch screen only Home and More stay. With no room for both the rail scrolls as before · alt: smaller items at high zoom · cost: a second rail size.

## Wording

- The Mac app menu says "Settings…", the rest "Preferences" · alt: one name.
- Dialog titles stay "Create a channel" and "Create a section" while the menu items say "Create channel" and "Create section" · alt: one name.

## Memory

- A closed window keeps its decoded pictures, up to the 64 MB budget: dropping them freed live heap (120 to 6 MB in the picture bench) but no footprint · alt: drop them on close · cost: about 25 lines, and 4 to 5 frames of placeholders on reopen.

## Messages with only files, and notifications taken back

- A preview reads "Sent a picture: name.png", your own "You sent a picture: name.png". A voice message is Slack's recorded audio only; other audio is "a file".
- A thread reply's notification goes once the focused window shows the reply in the thread pane, with nothing marked read at Slack · alt: keep it until the thread is marked read.
- A session Slack ends keeps its notifications; only signing out takes them.

## Reminders that fall due

- A due or overdue reminder counts on the Later tab, the workspace's tile, the tray and the Dock badge. Slack's help lists "overdue reminders" among what shows on its app icon. This adds to the decision of 2026-12-22 (docs/decisions.md), where the Dock counts mentions and unread direct messages · alt: the Later tab only · cost: an overdue item keeps the Dock at 1 or more until you complete or move it.
- Each reminder gets its own notification, also several in one minute, with one sound: the one for direct messages · alt: a sound of its own in Preferences.
- One that falls due while notifications are paused or off is never told later, only counted · alt: one notification when the pause ends.
- One that fell due while the app was closed is told at the next start. The first start after this update tells no old ones.
- The app asks Slack for the list before it notifies, so a reminder can come a few seconds late, up to about 15 with no connection.
- If Slack itself posts a message with a link to the saved message within five minutes of its time, only the first of the two notifies.
- A click opens the message, or Later when the message was deleted.
- Slack's to-dos without a message are not in our Later list, so they do not notify either.

## The window's place and size

- Kept in the app's own settings through Rune's window placement, not with `rune-mac`'s `remember_frame`: that names every window of the app, not only the main one, and does not return after closing the window.
- Written when the window is hidden or closed and at quit, so a forced quit loses the last move · alt: also a moment after each move.
- Full screen and maximised keep the last normal frame and open full screen or maximised again.
- A restored window reaching past its screen is resized and moved inside, once at start · alt: only when mostly off it.

## Copy image

- In the menu of a picture in Files and the Files tab, in the large view's More menu, and first in the message menu when the right click was on a picture. A link's picture is copied from its own address, the one drawn.
- From More or the keys the message menu lists every picture drawn, by name when there are several; Copy from a text field's own menu does not cancel a picture still loading.
- No Cmd+C in the large view: no source found that Slack copies the picture with it · alt: add it.

## Typed lists

- `- `, `* ` and `1. ` alone before the caret on a plain line start a list, always, as quotes do (no preference for it exists). `1) ` and other numbers do not.

## `+:emoji:`

- Reacts to the newest message someone or an app wrote: until Slack has sent the newest messages or the thread's replies, and after a jump into history, the text stays in the box · alt: react to Slack's latest or the cached one.
- Only alone in the box with nothing attached. An unknown emoji is sent as text; a reaction you have stays.
- With only join lines loaded and older messages out there, the press keeps the text, says the latest message isn't loaded yet and loads them: press again · alt: react by itself once they arrive · cost: a waiting reaction to keep and cancel.
- With no message at all the text stays, with "There is no message to react to yet" · alt: send it as text.

## Long paste offer

- 4000 characters or more in one paste. The offer goes when its pasted part is edited or deleted, on send, on dismissing and on leaving the conversation or thread. No offer in New message or the edit box.
- No offer for a link pasted over selected words, or when the box holds other text than the clipboard's plain text (some formatted pastes) · alt: offer the inserted text.
- The snippet takes the clipboard's text. A dialog holding text written in it keeps that text instead.
- A message over Slack's limit (`msg_too_long`) stays as a "not sent" row with its text, and the row says why.

## Company networks

- Automatic proxy scripts (PAC) are ignored: such a network connects directly or not at all · alt: ask the system per address · cost: separate code for macOS and Windows.
- With channels already cached, a proxy that asks for a sign-in shows as offline; the reason shows only with nothing cached · alt: say it in the banner.
- A SOCKS proxy is used too, with the host name resolved by the proxy.

## Refused writes

- A refused form keeps its text until that form opens again: closing the form then forgets it. It never opens by itself.
- Refused keywords are forgotten when Preferences closes on Notifications after showing them. Preferences does not send them again by itself.
- When Slack itself fails, the sentence is "Slack had a problem. Please try again."
- A temporary mute says it worked only after Slack answered.
- A failed message's reason is kept in memory only: after a restart it says "Not sent".

## Messages in the wild

- A message with nothing to show says "This message can't be shown here.", without a link: no action opens a message in Slack yet · alt: "This message has no text the app can show."
- An app's message of only rich text shows that text, not the `text` sent for notifications, also in notifications and previews.
- A `markdown` block shows as written, marks included · alt: read it as markdown · cost: a second parser for message text.
- A table shows its header and 10 rows, then 50 more a press; a data table has no sorting or pages · alt: Slack's pages and sorting · cost: state per table and controls in the header.
- A column is 60 to 280 pt, estimated from its longest text, and a narrow table stays narrow · alt: measured text, stretched to the message · cost: Rune has no text measure in core.
- A wide table scrolls without a scroll bar, by swipe, Shift+wheel or its keys, and its first column does not stay · alt: a bar, a pinned first column · cost: small for the bar, a second layout for the column.
- A table's text for search, copy and notifications is a line per row, cells between " | ", a data table's caption first; a number is as written ("$12.50") · alt: tab separated · cost: one line.
- An action cell is its fallback or its button's label as text, not a button · alt: a real button · cost: app interaction from a cell.
- A forwarded message with a table is drawn as blocks, as one with pictures · alt: its lines as text · cost: none.
- A video block is its title as a link and its description, without a picture.
- Beside a block nothing is known of, the lines of the message's `text` show whose words are mostly not in the other blocks.
- A picture in an attachment with no size from Slack (large image, thumbnail, image block) does not open and is not in Previous and Next · alt: take the size from the decoded picture · cost: the app would have to tell core the sizes.
- A thumbnail sits whole at its own shape inside its square, with no fold caret · alt: crop it to a square.
- A forwarded message with pictures is drawn as its blocks, without its controls; one without is text as before · alt: blocks always · cost: forwards look different.
- Files inside an attachment or a forward are a line each, a link to the file's page, without a picture · alt: file cards · cost: a second place for viewer, download and gallery.
- An attachment's `fallback` shows only when it draws nothing else, not for one with only buttons.
- Several files of one message gone for one reason share a line. A deleted one counts as one: Slack's mark is not counted.
- A bot is called by its `username`, then `bot_profile`, then "App". `bots.info` is asked only for messages only you see, as before · alt: ask for each · cost: a call per bot.
- A person of another company is named by the message's own `user_profile` until known; its picture is not used.
- An unknown person is "Unknown user", also in the box, a channel "unknown channel", a conversation "Unknown conversation".
- At most 500 underlined pieces of one message are marked.

## Two quick changes

- When Slack's answer to a pin, reaction, save, topic, hidden preview or Activity mark is lost, the app reads the thing again, once. If that fails too, your change stays on screen, is not stored, and a toast says "Slack didn't answer. The last change may not be saved." A topic or description also stays in its form.
- After a lost answer a topic or description counts as saved only when Slack has the sent text (trimmed, `&`, `<` and `>` escaped). Anything else shows as Slack has it, and yours stays in the form.
- An error Slack itself names, also `internal_error`, counts as a refusal · alt: read again first · cost: a read per refusal.
- A refused change you already replaced by another says nothing.
- `/topic` or `/purpose` sent while an earlier change of it is on its way counts as done. If Slack refuses it, a toast says so.
- An Activity item on an older page is not found by the read after a lost answer: your mark stays.

## Rate limits and names

- Slack naming no wait counts as 1 s, doubling to 30 s.
- After a pause the last opened conversation, thread, picture or person goes first; every other call keeps its order.
- Messages to one conversation go out one after the other · alt: at once, and a limited one is overtaken.
- A preference or pause of notifications waits at most 10 s, then says it failed: later ones wait behind it.
- Slash commands, app buttons, dialogs and the bytes of a file are never sent again: during a pause they fail at once.
- The app is ready without waiting for names. Until known, a person is "Unknown user"; a conversation waits at most 1 s for its authors.
- Lookups of people: 20 at once, 10 of them kept for what you look at, then 80 a minute. A thousand unknown DMs take about 12 minutes, the latest first.
- At a start the 100 latest DM people the cache knows are read again, the others when their conversation opens · alt: all · cost: 80 a minute for as long as it takes.
- Someone Slack does not know or may not show is not asked again for 10 minutes.
- Lookups that did not reach Slack are tried again after 30 s.
- Copying member names waits until all are looked up.
- Opening a conversation again reads its messages again · alt: trust the live events · cost: a missed event stays missed.

## Session, sleep and clock

- These codes from Slack end a session: `invalid_auth`, `not_authed`, `token_revoked`, `token_expired`, `account_inactive`, `user_removed_from_team` (the last is not in Slack's docs). `team_access_not_granted` does not: it can also be about one call.
- The "session has ended" banner shows over a conversation, as "Offline" does, not over New message, search results or views · alt: over all of them · cost: a banner slot around every pane, each layout checked again.
- A 401 or 403 on the live connection's upgrade ends the session, as before.
- "Sign in again" opens the same sign-in window as the "+", for any workspace, not only the ended one.
- Asleep: a check due every 2 s came 30 s late, on the app's own timer or the wall clock. Workspaces reconnect 0 to 2 s after a wake, each at its own time. A clock set 30 s ahead or a stalled app costs one reconnect too.
- More than 10 minutes since Slack was last heard: one full sync instead of the counts.
- Someone else who signs in to the same team loses the first person's New message and snippet text once Slack says who signed in, but still gets the team's cache and drafts, which are kept per team · alt: a cache per person · cost: a new cache path and a migration.
- A catch-up that cannot reach Slack runs once more after 5 s, then "Try again" or the next connection does it.
- Slack's clock is used from 5 s of difference on, for messages being sent and the look for one sent · not for reminders due and status expiry, which follow this computer's clock · cost: the clock passed to every place that asks for now.
- A message not sent for lack of a network is never sent again by itself: the row says so, and Retry sends it.

## Snaps at narrow and 200%

- The variants lay text out with the app's fonts · alt: the headless default, as the usual snaps do.
- A scene that cannot be set up in a small window is set up at its own size and then resized, listed in `resized-<variant>.txt` · alt: leave it out · cost: what a user would see on the way there is not shown.

## Sound for the open conversation

- With "System default" picked, a message on screen plays our Ping, as no notification carries the system's sound · alt: stay silent.
- The tone plays during the system's Do not disturb, as our other sounds do · alt: ask the system first · cost: separate code per system.
- A thread reply in the open conversation counts as on screen with its thread closed, as it never notified there · alt: notify for it.
- In the demo, live messages still sound only while the window is unfocused.

## Taskbar flash

- Every posted notification flashes on Windows, reminders included, and sounds with no notification do not · alt: only direct messages and mentions.
- Windows skips the flash while Focus Assist holds notifications back.
- A closed window has no taskbar button, so nothing flashes · alt: mark the tray icon.

## Low windows

- In a low pane the message box grows to fewer than 12 lines: the list keeps 96 pt and the box three lines where there is room · alt: let the box cover the whole list · cost: nothing shows of what you answer.
- Pending files scroll inside the box there, one row first · alt: smaller tiles · cost: a second tile size.
- A window under 650 pt holds the toast lower in views without a composer · alt: the same height everywhere · cost: it covers the empty view's button in a small window.
- A row nearly scrolled out keeps its whole toolbar below the chip, past the row's own end: the strip between, as wide as the toolbar, stays the row's while it is hovered · alt: draw the toolbar over the chip · cost: the row would paint over the chip too.
- In a wide pane of the clean layout the toolbar of the top row still reaches under the header or the unread bar, as rows report their place in narrow panes only · alt: move it down there too · cost: every hovered row in a wide pane reports while scrolling.
- A header name that is still cut shows its whole text as the title's tooltip, in place of "Conversation details" and its keys · alt: both in one tooltip.
- A topic with under 80 px left is dropped, then the disabled huddle button · alt: keep a stub of the topic.
- A menu that scrolls is sized once, ending 0.6 of a row down unless it already ends 0.4 to 0.65 down one · alt: a fade at the end.
- In a low window the profile card's photo shrinks, to 96 px at the least · alt: scroll to the name.
- Confirm, form and posting dialogs scroll their body above the buttons; forward, schedule, link and group dialogs stay as they were · alt: move those too · cost: a footer to split off in each.
- Up and Down now move between the Preferences sections · alt: Tab only.
- The rail's gap above Home shrinks when there is no room, so as many workspace tiles show as before · alt: one tile less.
- The sidebar search placeholder is our own text under the field, so it can end in an ellipsis · alt: a shorter placeholder.
- Where the window has no room for the side column's list, Cmd+Shift+D and "Show channel list" on each main header show it over the messages, under the title bar and beside the rail · alt: let the message column give way as it does for DMs · cost: in small windows a column too narrow to read.
- The list over the messages has no scrim, and a window grown wide enough docks it even where it was closed with Cmd+Shift+D before · alt: dim the messages; keep it closed.
- At 200% the bookmarks, a folder's links too, are reached through the header menu, as the bar is folded.

## Pictures

- A free fetch slot goes to the waiting picture drawn last, which includes rows just outside the window and rows behind the large view · alt: only what is in view · cost: core has to be told the rows in view.
- A link image with no reported size is shown whole in the fixed box, inside its edge, with room beside or above it · alt: size the box once the picture is in · cost: the row changes height.
- Message pictures and posters are decoded for their box; icons, thumbs, GIF picker tiles and playing GIFs stay at source size (a scaled playing GIF costs about 28% more instructions) · alt: size those too · cost: CPU for the GIFs; the source ratio has to be known first for icons and thumbs.
- The decoded budget stays 64 MB, though a long picture channel leaves about 145 MB of footprint behind · alt: 32 MB, about 110 MB · cost: 31% more instructions on a second pass through the channel (48 MB: 22%).

## Large sidebar

- The sidebar builds the rows in view plus one viewport (400 px at least) above and below · alt: less above and below · cost: more rebuilds while scrolling.
- Rows beyond that fold as one empty gap, so they are not drawn while they move · alt: build every row on the move · cost: a slow fold in a long section.
- A jump we cause (Home, End, a typed name) draws its rows in the first frame. An arrow key from a focused row that was scrolled far out of view can still draw one blank frame · alt: take the arrows too.
- Typing a name in the sidebar is matched in `slack-core`, so it finds rows that are not built; with Alt or Ctrl held only the built rows are searched.
- A sidebar row now tells a screen reader its place and the size of its section · alt: nothing, as before.
- The channel browser reads 3,000 channels you are not in, then "Load more" reads as many again. The Channels tab of search results keeps the note without the button.

## Nothing sent twice, nothing lost

- A disk that is full or cannot be written shows the workspace banner once until it is over, tried again every 30 s · alt: a toast · cost: gone after 5 s, and the text is still in memory only.
- A read mark waiting to be sent does not hide a newer message: until it is sent the mention count is Slack's, which may include read ones.
- A quit is held only for typed text (drafts, edits, unsent messages) a disk refuses, and asks "Try again" or "Quit anyway"; other data is lost unasked. A cache that could not be opened at start (memory only) never holds a quit · alt: ask for choices too, and for a memory cache · cost: more dialogs.
- Logout and shutdown are never held: what can be written is, the rest is lost · alt: hold a macOS logout · cost: macOS says the app cancelled it.
- A quit while the core thread is busy is held only when a direct write finds the disk full, read-only or failing, not for a file in use. "Try again" then keeps the dialog until the core answers · alt: wait for the core · cost: a slow quit.
- The quit check counts a draft in a cache file that cannot be opened as unsaved · alt: trust the last write · cost: text lost when the file does not have it.
- The damaged cache file stays as one `.damaged` copy until sign-out, and a second damage replaces it · cost: its size on disk.
- Damage met while running is repaired at once: the file is rebuilt, drafts and unsent messages it lost are written again from memory, and a sync refills the rest. Choices and folds it lost come back only from memory they still wait in · alt: write every choice again · cost: a second write path for each.
- A repair that fails is tried again every 30 s and at quit; until then nothing is written, and the banner says so.
- What a damaged or other version's file cannot give back is left out without a list of it.
- Every start checks the kept tables and their indexes (`PRAGMA integrity_check` per table); damage in messages shows only when they are read.
- Text, files and recordings: after a lost answer the next press looks back through 1,000 messages, then posts only when the message is not there. When it cannot tell it says so, and one press later it posts.
- Messages left by an earlier run are looked for too, whatever stopped them.
- Whether files may be there already is forgotten at a quit: after a restart they are uploaded and sent as new.
- A read mark that did not reach Slack is not said, and waits in memory for the next mark or connection · alt: a toast · cost: one per conversation while offline.
- A clip whose message is away plays in a bar that takes 44 pt under the window · alt: a floating picture · cost: a second layout and what it covers.
- Closing the window stops the clip · alt: a voice clip plays on · cost: controls outside the window.
- A clip is in sight while any of its message's row is, not only its player · alt: the player's own rect.
- A clip paused before you leave opens no bar and is freed · alt: a bar for it too.
- A message deleted while offline, in a conversation that is not open, is not noticed and its clip plays on · alt: check it on reconnect · cost: a request per clip.

## `/me` messages

- The words are slanted, the name and the grouping stay as for any message. Emoji and code blocks are not slanted.
- One line reads "Ana text" wherever it names the sender or would name nobody (notifications, announcements, DMs list, activity, Later, the thread parent's line), your own too ("Ana", not "You").
- A screen reader hears "10:42, Ana waves" for a row. A reminder says "In #general: Ana waves".
- A search result is marked only when the match carries the `me_message` subtype; whether Slack's search sends it is not recorded.
- `/me` draws no pending row: the message shows when Slack sends it back, as before.

## Named group DMs

- A custom name shows everywhere the member list did, and the group is still found by its people. No new cache column: the name column holds it.
- Which field carries the name, and the rename event, are guesses: docs/live-testing.md, "Named group DMs".
- `conversations.info` wins over the boot for the name, so a reply without it would hide one until the next sync.
- A group cannot be named or renamed from the app.

## Hidden sidebar items

- Unread messages, Threads, Later, Drafts & sent and People can each be hidden, for all workspaces, from Preferences > Sidebar or the item's own menu.
- Hidden ones are in the rail's More menu: a mention count, the number of drafts, or "New" for unread with no count. Hidden Threads mentions count on More.
- Later gets no shortcut: Slack's Cmd+Shift+S opens the workspace menu here.
- Option+Up and Down walk only what the sidebar draws.

## Rail with icons only

- The rail keeps its width, as the workspace tiles fill it; only the captions go and the items stand closer.
- The rail's menu opens on every rail control and the rail itself, the workspace tiles too.

## Advanced page

- Advanced replaces General, last in the list: the Enter choice, Other options (tray icon, Start at login), Download location, Search options · alt: keep General and add Advanced beside it · cost: one more page with two or three rows.
- Messages keeps one link line that leads to Advanced, where the Enter choice was · alt: no line · cost: people miss the moved choice.

## Spell check and clip speed

- Both are in Preferences > Messages, for all workspaces.
- Spell check languages: Automatic and one box per installed dictionary, hidden where the system lists none (macOS) · alt: a drop-down of one language, as Slack on Linux · cost: a long list to scroll past.
- A saved language that is not installed counts as not chosen and stays saved · alt: fall back to its base language · cost: one setting can check nothing it names.
- The list of dictionaries is read once a run · alt: read it each time the page shows · cost: a dictionary installed meanwhile waits for a restart.
- The default speed is for audio in messages, which has the speed button. Videos and your own unsent recording play at 1x: they have no button to change it back with.

## Saved drafts and a damaged cache

- A cache damaged while the core is stalled past the quit keeps only the saved drafts the rebuild can read (the damaged file stays as `.damaged`).

## Menus

- The menu bar has no "Check for Updates...": the app only checks at launch and daily · alt: add a check on demand · cost: a command in core and a result message.
- With a conversation window in front, Preferences and the Go picks go to the main window, and Hide sidebar and Open in new window are disabled · alt: let them act on the main window · cost: none.
- The header's More has Star, Mute and Copy of the row menu, not Move to, and Notifications only where the header has no bell · alt: the whole row menu · cost: two ways to the same in one header.
- A conversation the sidebar lacks has no Star, Mute or Copy under More · alt: build them from the header · cost: a second source for the items.
- A second click on "+" closes its menu and opens the file chooser · alt: one click only, as before · cost: none.

## Window polish

- "Reopen last closed window" goes back through the last 10 closed windows of the workspace in view, and passes over those open again. Signing out starts that list over, so what it closed cannot be reopened after signing in again.
- "How long ago" in the picture viewer of a conversation window moves only when that window redraws, not with events elsewhere · alt: redraw it each minute.
- A covered or minimised window keeps the view it has yet to take, so each publish copies the view twice to compare with it · alt: remember that it was already told · cost: more state per window.
- A mark owed for what showed read goes out as its second ends or at a quit, not the moment you scroll up or switch · alt: send at once · cost: a call in each place that leaves a conversation.
- An unread conversation quit within its first second in view stays unread, as when you leave it that soon · alt: mark it read at a quit · cost: read by a glance only when quitting.

## Threads view: live threads

- An item grows with the replies that come or are sent while it is listed, up to 20. Older ones then count as hidden. The view opened again starts from the 2 newest.
- The order stays until the view opens again or loads more: a new reply makes an item unread where it stands. A thread that is not listed does not join.
- After a reconnect the view, while shown, asks for its first page once. A listed thread outside that page (more than 20 active since) shows what was missed when the view or the thread opens again · alt: page through, or read each thread · cost: a request per page or thread.
- That page names only a thread's newest replies: earlier ones of the gap count as hidden and not as unread. A reply deleted in the gap stays shown, and a thread marked unread elsewhere in it stays read, until the view opens again · alt: read each changed thread · cost: a request per thread.
- A reply to a thread open in a thread pane does not make its item unread, until a mark from Slack lies before it. That can be the late echo of your own mark, for a reply that came in between.
- Counts that say no thread is unread clear the bold of the Threads row, not the numbers on the items.
- Slack deleting a reply no page named only lowers the root's count. While a delete of yours is on its way too, the hidden count can be one too high until Slack counts that one out.
- Slack's counts say that a thread is unread, not which. With no unread item the Threads row stays bold until the counts say otherwise, a page brings an unread thread, a reconnect names it or the whole list is loaded. With an unread item, reading it clears the bold · alt: ask for the counts again after each read · cost: a request per read.
- An unread thread a reconnect names outside the list keeps the Threads row bold until a page lists it, a first page that is the whole list lacks it, you read it or a mark says so, its root or kept newest reply is deleted (an earlier unread reply then shows no bold until the next counts) or you leave its channel. Unfollowing it elsewhere clears it only with such a whole list. Reading it in its pane sends no mark, so Slack and the next counts can still call it unread. More than 20 such threads fall back to the counts' rule · alt: mark it read in Slack · cost: a request per thread opened.
- Sending a reply marks a listed unread thread read with the call that opening it uses. A read or unlisted thread gets no call. A refusal is quiet.
- A deleted root takes its item away until Slack sends the tombstone.
- An event during the first load, for a message loaded nowhere, is lost: the page is what shows.
- Whether you may post in a restricted channel is not known, there as in the thread pane: Slack refuses the send and the row says why.
- Buttons and menus of app messages, and "show more" of text files, do nothing in an item: the rows come without those states.
- A reply box that opens with less than a card's room below glides its card towards the middle. With room below it opens where the line was.
- A command's answer or error in a card shows above the reply line while the card's box is open. Closing the box hides it until it opens again.
- A thread open in a conversation window has no box on its card: the card's box closes (the text is kept), and Reply brings that window forward to its box · alt: two boxes that share the text, as the main window's thread pane and a window have.
- `markdown` blocks: code has no syntax highlighting, task boxes are the characters ☐ ☑ and line breaks in a paragraph are kept. Previews and copy read them as mrkdwn, so an escaped `*x*` can read as bold there; search results without a `text` show the Markdown as written · alt: highlight by language, and escapes that survive mrkdwn.
- Clean up channels goes by the newest message read and the visits this app remembers (the last 5,000 conversations; a window of its own counts only through what you read there), and starts at 3 months. It has no find field and no bulk archive (that hits every member). Rows say "Unread messages", not how many: no count is kept. Switching workspace stops a run, and the one switched to says how far it got · alt: let it finish in the background.
- The description reminder asks on sends from the message box, a thread, a conversation window and New message. "Add descriptions" opens the first picture's dialog and you press Send again · alt: walk through every picture, then send.
- Unread messages limited to sections: a third chooser, kept per workspace on this computer. A deleted section falls out, and with none left all show. Shift+Esc still marks everything · alt: Shift+Esc follows the choice in that view.
- Files opens on "Recently viewed" once a file was looked at here: the large view (stepping included), a download, an open or its page in the browser count. A picture of a link preview is no file, and a clip played inside its message does not count. 50 per workspace. The list is not reordered while you look at it, only at the next opening · alt: move a row at once · cost: rows jump under the pointer.
- A recently viewed file's record is asked with `files.info` (15 rows at a time, 3 calls at once) unless a list already holds it, so the tab is empty with an error offline after a restart, and a file from a conversation you left drops out of sight until Slack allows it · alt: keep the records in the cache · cost: a table that must follow renames and deletes.
- A first sync that fails with nothing cached: the DMs list and the sidebar still read as empty under the error banner · alt: an error line with a Try again that syncs · cost: a retry command and a failed state in each list.
- Offline or after an error, a conversation with nothing cached is blank while it is asked for, not placeholders: nothing may ever answer · alt: placeholders while a request is out · cost: a publish when each request starts.
- A message not sent stays at the bottom; one of an earlier day gets its own header with the day in its time, not a day line · alt: keep it under its own day · cost: it moves up, out of sight.
- In the compact layout an unsent message of an earlier day shows its clock time only; the date is in the time's tooltip and spoken label · alt: a day beside the name · cost: a wider text line for one rare row.

## Accessibility

- The unread summary counts conversations and mentions as the badges do (a muted one only when it mentions you) and leaves out due reminders, Activity and threads. It is said with "Announce incoming messages" off too · alt: name the conversations · cost: a long sentence to sit through.
- A PDF page's text for screen readers is one description of at most 4,000 characters, in the order PDFKit gives it, with no headings, links or reading by line, and no OCR for scans · alt: a text element per line or OCR · cost: positions per line and their elements, or a Vision pass for each page.
- Time zone, contact sharing and discoverability settings are left out: they need undocumented Slack writes · alt: add them for demo only, or record the calls first · cost: probe work per setting.
- A dialog opened from a conversation window leaves you in the main window when closed · alt: go back to that window · cost: each way a dialog closes must say whether it led somewhere.
- A Threads card that goes with the focus in its box hands it to the card below, never the one above · alt: the nearest one.
- A pasted name picks a person only on an exact handle, display name or real name; a group is offered by the start of its handle or name, two at most; Slack is asked only about emails no known profile has · alt: match loosely or search Slack per name · cost: guesses, or one call per name.
- "Edit in browser" opens a snippet's edit page, else its file page, from the message, Files, search and large view menus · alt: edit in the app · cost: an undocumented Slack write.
- A sidebar hover that text does not read on is weakened, or turned to the other direction, before the text moves; saved themes' hover can change · alt: a text colour per state · cost: more tokens, and names that change under the pointer.
- The retry button on a side list hovers like a sidebar row · alt: the pane's hover · cost: no text reads on both the sidebar and that hover for some custom greys.
- The Unreads switch's track moves, or gets an edge, where the sidebar is close to its colour · alt: keep it flat · cost: it fades into some custom sidebars.
- The find box's focus ring and the Manage button's fill are not fitted to custom sidebars · alt: fit them too · cost: two more tokens.

## Message display

- The typing switch hides the line under message boxes only; yours is still sent · alt: stop sending it too · cost: others no longer see you type, which the setting does not say.
- Colour squares also show in shared message quotes and app blocks, not in one-line previews or link titles · alt: only your workspace's own text · cost: a flag through the drawing code.
- With emoji as text, a reaction tooltip shows a standard emoji at its text size and no picture for a custom one, while the one-click buttons on a message keep theirs · alt: names on the buttons too · cost: buttons as wide as the name.
- With emoji as text, "Make emoji larger" is disabled · alt: hide it.

## Notification exceptions

- "Reset to default" writes the current default level and unmutes. Slack clears the conversation's entry instead, so when the default changes later the conversation keeps its level and is listed again · alt: clear the entry · cost: a write Slack has not been seen to take.
- With the default at Nothing, a conversation's own level cannot be reset: Slack reads a written `nothing` as mentions, so "Reset to default" is off and says to mute. An own `nothing` is listed there too · alt: reset mutes it · cost: a reset that does more than clear.
- The list is the active workspace's, and only conversations known here · alt: ask Slack for the others · cost: a call per unknown conversation.
- The rows are a plain column: 350 rebuild in about 10 ms in a release build · alt: a virtual list · cost: folding rows and focus after removal by hand.
- The VIP sound is one choice for all workspaces, taken by each one's own VIPs; a batch still picks by kind, so a VIP's sound can lose to a direct message's · alt: let a VIP's lead the batch.

## Links

- A profile link's address (`/team/<id>`) is Slack's known one, not one its help pages give. A query after it is ignored · alt: send such links to the browser.
- A profile link opens the full profile in the main window, also from a conversation window. A mention still opens its card · alt: the card for links too · cost: a card with no name to hang from after a workspace switch.
- "Copy link" on a thread's first message names the thread only in that thread's own window · alt: everywhere in the thread pane · cost: two links for one message there.

## Header tabs

- Tabs are yours, per conversation, on this computer · alt: Slack's own tabs, which change for everybody · cost: an undocumented write.
- Tabs are not dragged in the header, only in "Edit tabs" · alt: drag there too · cost: a drag on buttons that press on release.
- Hiding Files also takes a window of the same conversation that shows it back to Messages · alt: leave that window on Files · cost: a tab kept per window.
- "Edit tabs" is in the header's "+" and the header menu, not in the bookmarks bar's "+" · alt: both.
- Header tabs come, go and swap at once, without the small fade: their row serves every conversation and folds in narrow and low windows, both instant · alt: fade after a change from the dialog · cost: bookkeeping per commit for a change behind a scrim.
- A hidden tab can still be moved in the dialog · alt: only shown ones move.
- The dialog has "Done" and no close cross · alt: add one.

## Linux and Windows desktops

- The desktop check sets the Windows runner to 1920x1080 after its first launch steps: at its own 1024x768 the window does not fit and nothing can snap to half · alt: run every step at 1024x768.
- Where window buttons lie over the title bar, every dialog keeps 40 from the top instead of 8, so a tall one is shorter and a centred one sits lower · alt: move only the dialogs that would reach a button.
- A conversation window keeps as much room left of its name as right of it, so the name stays centred · alt: use the free side and let the name sit off centre.
- The window buttons keep Rune's look and names, stay lit over a dialog's scrim, and Windows does not drag the window while a dialog is open · alt: none without changing Rune.
- The window opens centred on Windows and X11, so it lies on the screen whole, not where the system would cascade it · alt: centre only a window that was made smaller to fit.
- A window snapped or set below its minimum on Windows grows back once, and Rune keeps it on the screen. If the system refuses, it stays until it meets the minimum again · alt: leave it as the system put it.
- Nothing grows back on Linux, where a tiling window manager would fight it · alt: grow back under the known stacking desktops.
- The window buttons are no Tab stops and the accessibility checks leave them out, as for a system's own title bar · alt: ask Rune for keyboard reach.
- A start with no window (at login, to the tray) on Windows and Linux now prepares the graphics device and drops it again, as Rune does for a window factory · alt: skip the screen fit for that start.
- Where window buttons lie over the title bar, every menu and popover keeps 8 below the whole bar, even one that would open clear of the buttons · alt: push down only those that would reach a button.
- On Linux a second SIGTERM or SIGINT ends the app at once, but a SIGHUP never does, and the first other signal after a SIGHUP waits too: a logout sends both, in either order, and would cut the cleanup short · alt: any second signal ends it.
- A quit by signal that hangs is ended after 60 s, enough for the bounded waits of 8 workspaces (8 s and 6 s each) · alt: compute it from the workspace count.
- A quit by signal that has not ended after 20 seconds is ended, for a display server that is gone · alt: wait for as long as it takes.
- Show in Explorer stays `explorer.exe /select,`: on the CI runner Explorer selects nothing however it is asked, so there is nothing to compare a change against · alt: call `SHOpenFolderAndSelectItems` (a Windows API dependency and unsafe code in core).
- Linux records voice as WAV, about 5 MB a minute and at most 27 MB for the 5 minutes · alt: Opus in WebM · cost: libopus and a new file type.
- A recording cut short by a crash on Linux is a WAV whose header says it holds no audio; GStreamer still plays it, other players may not once it is sent · alt: write the sizes into the header at the next start.
- Where Windows has no Media Foundation or AAC encoder the card says to install the Media Feature Pack · alt: record WAV there · cost: the file's name is chosen before the recorder can tell.
- A Linux system with neither libpulse nor ALSA says recording is not available at the first press, not by a disabled button · alt: look for both libraries at launch.
- Linux shows no settings button on a refused microphone and no Try again · alt: none, the record button works again after Dismiss.
- On Linux a recording stops, and is kept, when its window loses the focus, since a covered window is not reported there. Our tray menu gets 10 seconds, and a recording started without the focus (by a screen reader) goes on until the window gets it and loses it again · alt: keep recording when covered · cost: a live microphone nobody sees.
- Stop or bin while the microphone is still opening can hold the window for up to 5 seconds, as Rune waits for the device · alt: cancel on a thread of its own, which has to be ordered against deleting the file.
