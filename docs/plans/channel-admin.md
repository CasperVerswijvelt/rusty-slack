# Channel admin (piece 17)

User goal: find a channel by size, age or kind; keep a channel's bookmarks in order; run a channel's settings without the official client.

## What main has (checked at a85fe4a)

Browser: search, join, create, public channels by name only. Bookmarks: list, add a link, open. Details: rename, topic, description, archive, leave (with rights, words for refusals, confirms). Gaps are the tasks below.

## Scope out

"Add an app" stays disabled (no documented call). "Recommended" sort (Slack's ranking is not known). Deleting a channel. Private to public. "Specific people" may post. Moving an existing bookmark into or out of a folder (no documented call). Remembering sort and filter after quit.

## Documented calls (docs.slack.dev, read 2026-12-24, user tokens allowed)

- `bookmarks.add`: `type` `link` or `local_folder`, `parent_id` = folder id, `emoji`. Folder has no `link` (`parent_with_link`). Also `too_many_tabs` (15), `too_many_bookmarks` (100), `invalid_emoji`, `invalid_link`, `permission_denied`, `restricted_action`.
- `bookmarks.edit`: `channel_id`, `bookmark_id`, `title`, `link`, `emoji` (`""` clears). No `type`, no `parent_id`. Folder: title only. Answer `{ok, bookmark}`. Also `not_found`.
- `bookmarks.remove`: `channel_id`, `bookmark_id`. Answer `{ok}`. A folder goes with its links; `folder_not_empty` when it holds anything else.
- No order argument anywhere. `bookmarks.reorder` is web-only with guessed arguments: OFF.
- `conversations.unarchive`: `channel`. Answer `{ok}`; the caller becomes a member. `not_archived`, `channel_frozen`, `restricted_action`, `not_in_channel`.
- `admin.conversations.convertToPrivate`, `admin.conversations.setConversationPrefs`: only an org admin's app token with an admin scope. Not our session: OFF.
- `conversations.list`: `types=public_channel,private_channel`, `exclude_archived`. No sort.

As the existing bookmark calls do, send both `channel`/`channel_id` and `bookmark`/`bookmark_id`.

## Off on real accounts

Constants in core, false: `BOOKMARK_ORDER_AVAILABLE`, `CONVERT_PRIVATE_AVAILABLE`, `POSTING_PERMISSIONS_AVAILABLE`. Pattern of `PROFILE_FIELDS_AVAILABLE` (crates/core/src/profile/edit.rs, crates/core/src/source/people.rs): the source trait has a `bool` method returning the constant, the demo and test fakes return true, the UI reads it from `ViewState`. No request is written in slack-api for these three (guessing one is worse than none): the constant's comment says the request must be added from the probe first. Off means: no drag, and the move items, the convert row and the posting permissions row are drawn disabled (docs/decisions.md: controls not built yet show disabled), for those who would have the right.

## Tasks

### T0 Interfaces (branch channel-admin). Model: opus
Create `crates/core/src/source/channel_admin.rs`: trait `ChannelAdminSource`, a supertrait of `SlackSource`, every method with an `Unsupported` default, fakes write an empty impl:
`bookmark_edit(channel, id, &BookmarkChange{title, link: Option, emoji}) -> Bookmark`, `bookmark_remove(channel, id)`, `bookmark_folder_add(channel, title, emoji) -> Bookmark`, `bookmark_link_add(channel, parent, title, link, emoji) -> Bookmark` (or widen the existing add if that is smaller), `bookmark_reorder(channel, &[ids])`, `bookmark_order_editable() -> bool`, `conversation_unarchive(channel)`, `conversation_make_private(channel)`, `can_make_private() -> bool`, `posting_permissions(channel) -> Posting`, `set_posting_permissions(channel, &Posting)`, `posting_editable() -> bool`.
slack-api methods (documented ones only) with mock server tests: edit, remove, folder add, add with emoji and parent, unarchive. `conversations_list` takes private and archived flags; callers keep today's behaviour.
Commands: `Command::Bookmark(BookmarkCommand)` and `Command::ChannelAdmin(ChannelAdminCommand)`, each enum in its own file with its own handler, as `ScheduledCommand`. Move `AddBookmark` into the first. `BookmarkCommand`: `Add{channel, folder: Option, title, link, emoji}`, `AddFolder`, `Edit`, `Remove`, `Move{channel, id, anchor, side}`. `ChannelAdminCommand`: `Unarchive{channel}`, `MakePrivate{channel}`, `SetPosting{channel, posting}`. Handlers for new variants may be stubs until T2 and T4, on this branch only.
Accept: workspace builds, touched tests and fast gate green.

### T1 Channel browser (after T0). Sonnet
Core (`channels.rs`, split sort and filter into `channels/browse.rs`): `BrowseSort {NameAsc, NameDesc, Newest, Oldest, MostMembers, FewestMembers}`, `BrowseKind {All, Public, Private, Archived}`, `hide_mine: bool`, on the browser's model, `Command::Browse...` in the existing browser command family. `created` and member count feed the sort; unknown count or date sorts last in both directions; ties by name then id. With a query, name matches stay ahead of topic matches, each group in the chosen order. `All` leaves archived out, as today; `Archived` loads its own list at first choice (`exclude_archived=false`, keep only archived), with its own loading, error, retry and partial state. Private channels appear (yours only, Slack returns no others); channels of yours missing from a partial list stay as they are today. "Hide my channels" hides joined ones. Other users of the list (Cmd+K, `#` completion, search's Channels tab) show the same as before. Choices last until quit, per workspace.
UI: a row under the search field: result count at the left ("N channels"), then menus "Any type" (Any type, Public, Private, Archived) and "Sort: A to Z" (A to Z, Z to A, Newest channel, Oldest channel, Most members, Fewest members), and a checkbox "Hide my channels". Existing menu and checkbox components. Empty state per filter in plain words with "Clear filters". Choosing scrolls to the top and keeps the search text. An archived row says "Archived" and opens the channel, never joins it. Keyboard: tab order search, type, sort, hide; arrows in the list unchanged.
Tests (core): each sort with ties and unknowns; query groups keep order; hide mine; archived loads once, its failure leaves the main list intact and retries; private rows never leak into Cmd+K. App (existing `channels.rs` or `browser_list.rs`): choosing a sort reorders and scrolls to top.

### T2 Bookmarks core (after T0, parallel to T1, own worktree). Model: opus
`bookmarks.rs` (split into `bookmarks/` when near 800), `sync/bookmarks.rs`, demo. `BookmarkRow` gains `kind {Link, Folder, Other}`, `children`, `editable`, and a pending mark. Order by rank as today; children under their folder; a child whose folder is unknown shows on the bar.
Edit, remove, move, add and add folder are shown at once and rolled back alone on refusal with Slack's reason in words. Each write rolls back only its own change: overlapping writes on one or several bookmarks, and a refetch or event during a write, neither lose a newer change nor bring back an old one. Moves of one channel are sent one at a time, last order wins. Links: http and https only. Title at most 256 characters, link 2048; an empty title takes the host as today, a folder needs a name. Only `Link` and `Folder` are editable; anything can be removed. Edit and folder results reach the form as `BookmarkAdd` does today. Demo: seeds a folder with two links in the channel with bookmarks, answers every call, order on.
Tests (core, `tests/bookmarks.rs`): edit, remove, folder remove, move each roll back on refusal with text; refusal after a refetch; two overlapping edits where the first is refused; event during a pending edit; children and orphan; move with the switch off sends nothing.

### T3 Bookmarks UI (after T2, same worktree). Sonnet
`app/ui/bookmarks.rs` (split to `bookmarks/`). Right-click on a chip (and Shift+F10 or the menu key when focused) opens: Open link, Copy link, Edit bookmark, Move left, Move right (disabled at the ends and while order is off), Remove bookmark (red). Folder: click opens a menu of its links with "Add a bookmark" at the end; right-click: Rename folder, Add a bookmark, Move, Remove folder. Links inside a folder: same actions, reachable by right-click on the menu row or a submenu, whichever the menu component supports. The "+" chip: menu "Add a bookmark", "Add a folder". Form: Link, Name, emoji (the existing `form_modal` emoji field). Remove asks: "Remove this bookmark?" "It is removed from the channel for everyone." and for a folder "The folder and the N bookmarks in it are removed from the channel for everyone."
Drag: `ListDrag` in `arrange_drag.rs` gains an axis (vertical, horizontal), no second copy. Items in "More" move through the menu. A drag never opens the link. Glide and mark use existing tokens.
Tests (app, in an existing file if one fits): horizontal side and drop order; a drag does not open the link; with order off the move items are disabled and nothing drags.

### T4 Channel settings core (after T1, branch channel-admin). Model: opus
`sync/details.rs` is 721 lines: new code goes to `sync/channel_admin.rs`. `PERMISSIONS` adds `UNARCHIVE_CHANNEL`, `MANAGE_CHANNEL_POSTING_PERMISSIONS`.  Rights: `unarchive` (archived, Slack's answer; without an answer admin or creator), `make_private` (live, public, not general, admin, switch on), `posting` (live, member or admin, Slack's answer, else admin, switch on).
`Posting {post: Everyone|Admins, threads: Everyone|Admins, mentions: bool}`; when post is Everyone, threads is Everyone. Loaded with the details when the switch is on, optimistic with rollback.
Unarchive: not optimistic (as archive). On success the channel is live, you are a member, its row is back in the sidebar without a restart. Archive, ours or live (`channel_archive`, `group_archive`): the row leaves the sidebar, store and unread counts; an open channel stays readable. Live unarchive brings a member's row back. `channel_deleted`/`group_deleted` (documented, `{channel}`, not parsed yet: add to slack-api gateway/events.rs): the row goes and an open one closes. A sync that read the list before the event must not bring the old state back (`member_changes` and `keep_membership`, model/unread.rs:150, sync/full.rs:127,168).
`ArchivedBar {channel, name, can_unarchive}` on the view next to `JoinBar`: replaces the composer for an archived channel, also in threads. Drafts are kept. A send refused with `is_archived` says so in words.
Make private: optimistic with rollback; row, header and browser show the lock.
Words for each refusal, naming the reason: `restricted_action`, `not_authorized`, `cant_archive_general`, `not_in_channel`, `channel_frozen`, `not_archived` (treat as done), `already_archived` (treat as done), `user_is_restricted` on topic and description, else the generic line.
Tests (core): rights table; unarchive ok and refused; archive event removes the row and a stale sync does not restore it; unarchive event restores; posting rollback; make private rollback; switches off give no rights.

### T5 Channel settings UI (after T4). Sonnet
Settings rows in Slack's order: Channel name, "Posting permissions" with a one-line summary and Edit, notifications, then "Change to a private channel", "Archive channel for everyone" or "Unarchive this channel". Rows without the right are not shown. Posting dialog (520, stacked): "Who can post" and "Who can reply in threads" radio groups (Everyone, Workspace admins only), checkbox "Allow @here and @channel mentions", Cancel, Save Changes (disabled until changed). Convert dialog: "Change #name to a private channel?", bullets "Only people in the channel can find it or read it", "A message in the channel tells members about the change", "Only an owner or org admin can make it public again", button "Change to Private". Unarchive dialog: "Unarchive this channel?" "The channel opens again for everyone, with its members and history. You are added to it.", button "Unarchive Channel". Busy, error and closing as the archive confirm.
Archived bar in place of the composer: "You are viewing #name, an archived channel", buttons "Unarchive" (when allowed) and "Close Channel" (goes back to the last conversation). Same swap as the Join bar.
Tests (app `details.rs`, `join_bar.rs`): archived bar replaces composer; unarchive asks first and sends one command.

### T6 Close. Sonnet
Scenes for: browser with sort menu, archived filter; bookmarks menu, folder menu, edit form; settings, posting, convert, unarchive dialogs, archived bar. README features, docs/live-testing.md probe section, docs/reference/slack-web-api.md facts above, docs/decisions.md, docs/review-later.md defaults. Delete this file.

Order: T0; then T1 beside T2 (worktree channel-admin-b); then T4 beside T3; then T5; T6; review; land.

## Rulings from the plan review
- T4: an archived row leaves the sidebar but stays open: drop the row, set `window.visiting` to its record, persist, `member_changed(false)`, keep the facts; ignore `Left` for an archived channel that is open. A full sync that drops the selected conversation because it is archived sets `visiting` too.
- T4: Close Channel goes to the previous conversation that is in the sidebar, else Home; not plain Back.
- T4: after unarchive (ours or live) read `conversations.info`; when you are a member insert the row as `insert_channel` does (sync/channels.rs:237), so `m.joined` beats a stale sync.
- T4: archive, unarchive, leave and convert patch both cached browser lists; a private channel you left goes from them.
- T4: opening an archived channel also asks `permissions.info` for `can_unarchive`; until it answers admin or creator.
- T4/T5: one "composer replaced" enum (join or archived) is what every reader asks: core record/view.rs:240, app composer.rs:66, edit_flow.rs:423, pending_files.rs:78, messages.rs:121, join_bar.rs:90.
- T1: an archived row (click and Enter) sends `Command::OpenLinked` (sync/link_open.rs:46) and closes the browser.
- T1: `#` completion (model/ac.rs:212) and search's Channels tab (search_state/rows.rs:147) read the list unfiltered: leave private and archived channels you are not in out of both; test all three readers.
- T1: the row cache (channels.rs:310) is keyed on sort, kind and hide too, and a membership change rebuilds while hiding.
- T1: the archived load may read 30 pages (live channels come along); the partial note stays.
- T3: links in a folder: `menu.rs` gets `Item::secondary(..)`: right-click, or Shift+F10 on the highlighted item, replaces the menu with that link's own menu. A folder in "More" opens its menu in place of "More".
- T3: `form_modal` `Spec.second` gets an initial value, and `require_change` covers all fields.
- T3: `ListDrag` axis: x and w for the side, a vertical line; chips glide with `frame_motion`; the list's name holds team and channel.

## UI task check
States: browser loading, error, empty per filter, partial; forms busy, error; dialogs busy. Animations: menus, dialogs and bar swap use what those components do already; reordering bookmarks uses the arrange glide. Everything created can be edited, moved and removed again. Looks: Slack's own, snaps light and dark judged by the orchestrator.

## Decide yourself
Small wording, spacing from docs/reference/slack-ui.md, file splits. Anything unsettled: closest to Slack, list it in the report.

## Defaults taken
- No "Recommended" sort; opens on A to Z.
- Bookmark order, change to private and posting permissions only in the demo.
- Posting: everyone or admins, no named people.
- Archived rows appear only under the Archived filter.
- Convert offered to admins only.

## Progress
- [x] T0 - [ ] T1 - [x] T2 - [ ] T3 - [ ] T4 - [ ] T5 - [ ] T6
