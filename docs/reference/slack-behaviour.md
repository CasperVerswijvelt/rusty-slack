# Slack desktop behaviour reference

For phase 1. Mac shortcuts only (Windows and Linux replace Cmd with Ctrl and Option with Alt). Every section names its source. What Slack does not publish is marked "not documented", with what it rests on.

## Keyboard shortcuts

Source: `https://slack.com/help/articles/201374536-Slack-keyboard-shortcuts` and, for navigation, `https://slack.com/help/articles/115003340723-Navigate-Slack-with-your-keyboard`. `*` varies by keyboard layout. `**` only works in the desktop app.

### Basics

| Action | Shortcut |
|---|---|
| Compose a new message | Cmd N, Cmd Shift K |
| Unsend a message | Cmd Z |
| Set your status | Cmd Shift Y |
| Open preferences** | Cmd , |
| Resize the left sidebar | Left or Right arrow (after F6 to focus it) |
| Hide the right sidebar | Cmd . |
| Create a canvas | Cmd Shift N |
| Upload a file** | Cmd O |
| Search | Cmd K or Cmd G |
| Search in the current conversation | Cmd F |
| Start, join, leave or end a huddle | Cmd Shift H |
| Close window | Cmd W |
| Reopen last closed window | Cmd Shift W |
| Open the People view | Cmd Shift E |
| Toggle full screen | Ctrl Cmd F |
| Quit** | Cmd Q |

### Navigate

| Action | Shortcut |
|---|---|
| Jump to a conversation (search menu) | Cmd K |
| Jump to the most recent unread message in a conversation** | Cmd J |
| Previous or next unread channel or DM | Option Shift Up, Option Shift Down |
| Previous or next channel or DM in the sidebar | Option Up, Option Down |
| Back, forward in history | Cmd [, Cmd ] |
| Open Home | Ctrl 1 |
| Browse DMs | Cmd Shift K |
| Open Activity** | Cmd Shift M |
| Open More | Ctrl 0 |
| Open Threads** | Cmd Shift T |
| Browse channels** | Cmd Shift L |
| Open conversation details | Cmd Shift I |
| Focus next, previous section | F6, Shift F6 |
| Expand or collapse all sidebar sections | Option click |
| Open in a new window | focus the sidebar item, Cmd Enter |
| Open the Unreads view | Cmd Shift A |
| Switch workspace | Cmd [number] (number shown on hover in the rail), Ctrl Tab, Ctrl Shift Tab |
| Expand or collapse the workspace switcher | Cmd Shift S |

Search menu (Cmd K): Enter opens the selected conversation, but once the text holds a filter (`from:`, `in:`, `has:`, `before:`, `after:` with a value) Enter searches the text instead.

Phase 5 choices where Slack documents nothing (details in `docs/review-later.md`, "Sidebar and navigation"): section collapse is local to the app and not synced; Option+Up/Down walk the visible sidebar rows, top items first, collapsed rows skipped, and Option+Shift+Up/Down only unread ones, without wrapping (D16); history keeps 50 entries per workspace (D15).

### Read and unread

| Action | Shortcut |
|---|---|
| Mark all messages in the current conversation as read | Esc (not while typing, no menu open) |
| Mark all messages as read | Shift Esc |
| Mark a message as unread | Option click |
| Mark all messages above the focused one as unread | U (message focused) |
| Unreads view: move between messages | Up, Down |
| Unreads view: mark a group as read | Esc |
| Unreads view: open or collapse a group | Left, Right |

### Reading a conversation

Source: the navigation page above. From the empty message field press Up to start moving between messages, then: Page Up or Page Down, Home (oldest), End (most recent), Cmd J (first unread), Fn Shift Up or Down (start of the previous or next day), Space (scroll), Right (enter the message's thread), Left (back from a thread).

### Message actions (message focused)

| Action | Key |
|---|---|
| Edit your message | E |
| Delete your message | Delete |
| Open or reply to thread | T or Right |
| Forward | F |
| Pin or unpin | P |
| Save | A |
| Mark unread | U |
| Remind me | M |
| React | R |

Source: shortcuts page, "Take actions on messages". Pressing Up in the empty field edits the last message you sent (a preference makes it focus the last visible message instead).

### Format messages (cursor in the message field)

| Action | Shortcut |
|---|---|
| New line | Shift Enter |
| Bold, italic, underline | Cmd B, Cmd I, Cmd U |
| Strikethrough | Cmd Shift X |
| Link | Cmd Shift U |
| Quote | Cmd Shift 9 |
| Code, code block | Cmd Shift C, Cmd Option Shift C |
| Bulleted list, numbered list | Cmd Shift 8, Cmd Shift 7 |
| Apply markdown | Cmd Shift F |
| Undo formatting | Cmd Z |

## "New messages" divider

Not documented on a Slack help page. What public pages support, and what phase 1 confirms on a live workspace:

- Slack keeps one read cursor per conversation. Messages after it are unread. The public API names it: `conversations.mark` "Sets the read cursor in a channel" with `channel` and `ts` (the message to mark as most recently seen). `https://docs.slack.dev/reference/methods/conversations.mark`
- A conversation with unread messages is bold in the sidebar. `https://slack.com/help/articles/201457107-Send-schedule-and-draft-messages`
- Cmd J moves focus to the first unread message. `https://slack.com/help/articles/115003340723-Navigate-Slack-with-your-keyboard`
- Not documented, to confirm in phase 1: a horizontal rule with a "New" label above the first message newer than the cursor, fixed at the cursor as it was when the conversation opened (it does not move while you read), gone after you leave and come back once the cursor reached the latest message.
- Not documented: where the rule sits when the cursor is older than the loaded history (assumed: the top edge of what is loaded, with a fetch of older messages on scroll).
- Confirmed by Slack's public web client bundle (`https://a.slack-edge.com/bv1-13/modern.vendor.*.min.js`, found from `https://app.slack.com/client/`, component `UnreadDivider`): the divider is an `<hr>` followed by a label with the text "New". Only the rule and label are confirmed, not the position rules above.

## Marking messages read

Documented:

- Esc marks the current conversation read when you are not typing and no menu is open. Shift Esc marks everything read. `https://slack.com/help/articles/115003340723-Navigate-Slack-with-your-keyboard`
- Option click on a message, the message menu "Mark unread", or U marks it unread to come back later. `https://slack.com/help/articles/201374536-Slack-keyboard-shortcuts`, `https://slack.com/help/articles/201457107-Send-schedule-and-draft-messages`
- In the Unreads view, "Mark as Read" clears a conversation, "Mark All Messages Read" clears all, and Undo restores them. `https://slack.com/help/articles/226410907-View-all-your-unread-messages`
- Replying to a message in Activity marks it read. `https://slack.com/help/articles/19693583638803-Get-your-work-done-from-the-Activity-view`
- The read cursor is written with `conversations.mark`. `https://docs.slack.dev/reference/methods/conversations.mark`

Chosen in phase 5, not documented by Slack (defaults in `docs/review-later.md`, "Sync, data and performance" and "Messages"):

- Mark unread writes the cursor to the chosen message's ts minus 1 µs, so that message and all after it are unread (the help page's "above the focused one" wording is not what the cursor can express).
- Mark all read runs one `conversations.mark` per conversation, spaced out; a single mark goes ahead of them. It marks what was unread at the press: a queued mark sends the newest message position of that moment, so messages that come later stay unread. A newer cursor from Slack (another device read further) raises a queued mark and is never moved back; server values never cancel it. Undo restores the old cursors, except where another device read further.
- Slack's read position is the only truth: every `*_marked` event (ours included), reconnect counts and full sync show as they are. A local mark shows at once and its cursor is sent as it is at send time, so Slack ends at the user's last action; a conversation with a mark still to send keeps its local state, and so does one whose read state changed here after a counts or full-sync fetch began (until the next server value). A full sync whose cache write fails still raises a queued Mark all read to Slack's newer cursor. A refused mark shows a toast and the next server value.
- Cmd J goes to the message under the "New" divider, not to the newest unread one.

Not documented (confirm when building phase 1): when the cursor advances on its own. The working assumption is: conversation open, window focused and the list scrolled to the bottom, after a short delay. Phase 0 never writes the cursor (read-only).

## "Unread mentions" jump pill

Not documented on a help page. Seen in the shots: a fully rounded pill with a down arrow and the label "Unread mentions", floating over the bottom of the sidebar list (122.5 x 22 at x 100, 7 above the sidebar card bottom, see `slack-ui.md`). Assumed behaviour, to confirm: it appears when a conversation with an unread mention is below the visible part of the sidebar, and a click scrolls the sidebar to it. An up variant for mentions above the visible part is expected but not in the shots. Mention counts per conversation come from `client.counts` (`mention_count`, see the T2 plan).

## Other behaviours documented

- Unreads view: sort (like the sidebar, alphabetical, recommended, newest activity, oldest activity), filter by sidebar section, groups collapse. `https://slack.com/help/articles/226410907-View-all-your-unread-messages`
- Confirmed by the same public web client bundle (strings, no sign-in): the thread reply checkbox reads "Also send as direct message" in a DM, "Also send to the group" in a group DM and "Also send to #channel" (channel name bold) in a channel, with the tooltip "Choose this if you'd like your reply to post in the main conversation, too" (DM, group DM) or "... post in the channel, too". The reply field placeholder is "Reply to thread…" or "Reply…" (the shot shows "Reply to thread..."). The delete confirm is titled "Delete message" with the body "Are you sure you want to delete this message? This cannot be undone.", its primary button is "Delete" (danger type, focused on open) next to "Cancel". It also shows a preview of the message under the text.
- Threads view lists threads you follow, unread ones first. By default you are notified of replies to all threads in one-to-one DMs, and in channels only for threads you started, replied to or were mentioned in. `https://slack.com/help/articles/115000769927-Use-threads-to-organize-discussions`
- Activity: a numbered badge on the Activity item counts unread notifications. Filters include Unreads, Mentions and Threads. R marks an item read, C clears it. `https://slack.com/help/articles/19693583638803-Get-your-work-done-from-the-Activity-view`

## DMs, Activity and Later lists

Documented (read 2026-12-24):

- From October 2026 To-dos replaces Later. Later's tabs were In progress, Archived and Completed, and archived items moved to Saved. `https://slack.com/help/articles/55757634348435`
- Activity's filters in the All view include Unreads, Mentions, Threads and Reactions, and a toggle shows only unread items in a view. `https://slack.com/help/articles/19693583638803`
- The DMs list has a search bar and a filter. `https://slack.com/help/articles/212281468`

Not documented: what Slack does with a row that is read while Unreads is on. We follow our sidebar's rule (a guess): it stays while the pointer is over the list or a menu from it is open.

## Sidebar filters

Documented:

- "Manage my sidebar" at the top of Home sets how the sidebar is filtered and sorted, and hides or shows muted conversations ("Hide muted conversations"). A muted conversation with a mention still shows its numbered badge. `https://slack.com/help/articles/212596808`
- A section's menu has its own "Filter", which wins over the sidebar's. `https://slack.com/help/articles/360043207674`

Chosen here (details in `docs/decisions.md`):

- The filters are "All conversations", "Unreads only", "Mentions only" and "Active only", a section also "Same as sidebar". "Active only" hides conversations with nothing for 30 days (the age is our choice).
- The sidebar's sort is in "Manage my sidebar", a section's own in its menu (Priority is not built).
- The open conversation always shows. A row that stops matching because its state changed stays while the pointer is over the sidebar or its menu is open.
- A section where nothing matches keeps its header.
- The choices stay on this computer; Slack's `sidebar_behavior` pref is only read, as the start value.

## Arranging

Documented (read 2026-12-24):

- You can drag and drop any conversation to a section. A custom section has an optional emoji and its own filters and sorting: alphabetically, by Recency or by Priority. "Bulk manage conversations" moves several at once. `https://slack.com/help/articles/360043207674`
- Default sections can be clicked and dragged to reorder. "Manage my sidebar" has "Filter and sort". Preferences > Navigation, "Configure these tabs in the navigation bar": check boxes show or hide items, which are reordered by drag and drop or with arrows. `https://slack.com/help/articles/212596808`
- Workspaces are reordered by clicking and dragging their icons. `https://slack.com/help/articles/1500002200741`

Not documented: what Priority means, and the request a section reorder sends.

## VIPs and custom emoji

Documented:

- Preferences, "VIP": search and select people, "Remove". The switch "Always allow notifications from VIPs" lets their messages through Do Not Disturb (no default stated). Their direct messages and mentions show in "VIP unreads" at the top of the sidebar. Activity, "Filters", "VIP". At most 300 people and apps. No marker icon, profile entry or row menu entry is described. `https://slack.com/help/articles/34963579361683-Add-contacts-as-VIPs`
- Custom emoji: "Add Emoji", "Upload Image", "Give it a name", "Save". JPG, PNG or GIF; "Square images under 128KB and with transparent backgrounds work best"; a GIF has at most 50 frames. Alias: "Add Alias", "Choose Emoji", "Enter an alias". `https://slack.com/help/articles/206870177-Add-custom-emoji-and-aliases-to-your-workspace`

## Clean up channels

Slack's "Manage my sidebar" has "Clean up your channel list" under its quick tips: a picker "Show channels I haven't viewed in:" with a timeframe, check boxes, then "Leave Channels" or "Mute Channels". Source: https://slack.com/help/articles/212596808

Slack's API gives no last view time, so the app goes by `last_read` and its own record of opened conversations.
