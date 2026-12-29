# Daily gaps

Branch `daily-gaps`, landed in three parts. Deleted before the last landing.
Out of scope: undocumented Slack writes on real accounts, drafts sync with Slack, scheduling.
Decide small details yourself, follow what Slack does, and note a default in `docs/review-later.md` (replace the older note it contradicts).

## Part 1

- [x] A1 Frequently used emoji. Kept table `emoji_use` (name, count, last used) per account, copied from the `status_recents` pattern, at most 100 names (drop the least used, oldest first). Counted in core: a reaction you add (never a removal or a failed write), and each distinct emoji in a message you send (`:name:` and unicode, skin tone folded onto the base name), once per message, on every send path that ends in a message, never on a retry. Rank: local count plus a weight that falls with the place in Slack's own list (`quick_reactions::from_prefs`), so one use does not beat a long history; then a fixed starting set. The picker's first group is "Frequently used" (at most 3 rows, unknown or removed custom names skipped, order fixed while the picker is open), reached like other groups. Quick reactions and autocomplete that use "most used" today use the same ranking. Forgotten at sign-out.
  Tests: rank (seed only, local over seed, ties, bound), counting (add yes, remove no, retry no, twice in one message once), store keep and clear, picker group first and reachable by keyboard.
- [x] A2 Sound on send. `Settings` switch, off by default, in the sound part of Preferences. Core says when a message you wrote here goes out (channel, thread, new DM, files, GIF, forward); the app plays it through the existing player. Not for a retry, not for messages sent on another device, not when the send is refused before it leaves. One sound per press. Independent of paused notifications.
  Tests: off plays nothing, on plays once for a channel and a thread send, another device's message plays nothing.
- [x] B1 `/me` messages. Core marks the row; the text is italic (keeping links, mentions and emoji), the name stays as in Slack. One helper makes the one-line form: where a surface writes "Ana: text" it becomes "Ana text". Rows, threads, search, DMs list, activity, Later, reminders, Drafts and sent, notifications, announcements, screen reader sentence. A demo scene shows one.
  Tests: one per text maker in core, one app test for the italic row.
- [x] B2 Named group DMs. `conversation_name` and the paths beside it (`link_open.rs`, `window.rs`) give the custom name first: a `name` or `name_normalized` of an mpim that is not an `mpdm-` handle, or a tolerant read of a name in `properties`, else the member list. Also in boot, info and rename events, search by both the custom name and member names. A "pending" probe section in `docs/live-testing.md`.
  Tests: each field form, blank and handle names fall back, wrong types do not break the parse, rename event, switcher finds it by name and by member.

## Part 2

- [x] C1 Sidebar top items. A `Settings` list of hidden top items (default none hidden, unknown names ignored). A Preferences section with a switch each. Right-click (and the menu key) on a top item: hide it, or open the Preferences section. Hidden items are listed in the rail's More menu with their unread marks, and shortcuts keep working. Later gets Slack's shortcut if it is free. The open view stays open when its item is hidden.
- [x] C2 Rail with icons only. `Settings` switch, in Preferences and in a right-click menu on the rail. Names stay in tooltips and accessible names; badges stay. `rail.rs` is at 799 lines: split first.
- [x] C3 Spell check switch (default on, all text fields that check today) and a default clip speed (1, 1.5, 2; a clip whose speed you changed keeps its own).
- [x] D1 Saved drafts. New kept table `saved_drafts` (id, composer key, text, updated_at); the `drafts` table stays as it is. "Save as draft" in the box (disabled with no text) moves the text there in one transaction and clears the box; attached files stay in the box. The box offers the saved drafts of this conversation when there are any (a button with the count and a menu). Opening one swaps: text in the box becomes a saved draft, the opened one leaves the list, in one transaction. The Drafts view lists saved drafts beside the current one, with Edit, Send, Copy text, Delete; its count includes them. A failed write keeps the text in the box and says so. Works for threads. Sign-out clears them.
  Tests: migration from the current schema with every kept table filled loses nothing; swap; save with a failed write; restart; send from the view removes only that entry; two saved drafts for one thread.

## Part 3

Design: one reply box at a time, opened in its card. Not an extra `OpenConv` per card: those hold a whole channel each and count as windows for reading and notifying. A card is one more `Pane`, so the toolbar, menu, reactions and composer are the ones of the thread pane. Branch multi-window rewrites `core/model/messages.rs`, `model/open.rs`, `sync/history.rs`, `writes.rs`, `take_back.rs`, `realtime*`: new code goes in files of its own with small hooks there.

- [x] E1 Core: the threads on the list are live and take actions. Model: opus
  A listed row is a loaded copy like a channel or thread row: `Model::copies`, `update`, `redraw`, `remove`, `restore` and the reply path (`model/messages.rs`) reach `views.threads` entries too. So a reaction, edit, delete, pin and save on a listed row are sent, drawn at once and rolled back when refused, and live replies, edits, deletions and reactions of a listed thread show. A reply you send to a listed thread shows as pending, then confirmed or failed with Retry and Delete, whether its channel is open or not, once. Sending a reply marks that thread read, as Slack does. The list keeps its order while it is on screen; the count of hidden replies stays right. `box_shown` (`model/extra.rs`) counts a box open in a card. `ThreadItem` says what the box needs: whether replying is possible (archived, not joined, not allowed) and the "also send to" label. Threads not on the list cost nothing, an event for one is a map lookup at most.
  Tests: reaction, edit, delete on a listed row while another channel is open (sent, drawn, rolled back); live reply, edit, delete, reaction; a sent reply pending, confirmed, failed, retried, and not twice when the socket is faster than the answer; the same thread open in the pane and listed stays the same in both; a page load finishing late does not undo a newer event.
- [ ] E2 App: rows of the Threads view with the hover toolbar, reactions, message menu, Later, edit in place and files, through a card `Pane` that `pane_info` resolves. A press on a control does not open the thread. Keyboard as in the thread pane: Tab steps cards, the arrows go through rows of the list, the menu key and the row shortcuts work, one ring.
- [ ] E3 App: a "Reply..." line in every visible card (it shows the start of the thread's draft when there is one) that turns into the real composer when pressed, one at a time, with files, emoji, mentions, "also send to" and saved drafts. The draft is the one of the thread pane. When the pane shows this thread, Reply goes to the pane's box. Esc gives the focus back to the line and keeps the draft. A box that scrolls out of view keeps its text and the focus never lands nowhere. After sending the box stays open and empty.

## Defaults and rulings

- Drafts with files: the files stay in the box, only the text is saved.
- The Threads view opens one reply box at a time; the others are a line that looks like a box.
