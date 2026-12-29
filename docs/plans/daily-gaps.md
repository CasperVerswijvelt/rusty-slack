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

- [ ] E1 Threads view: hover toolbar, reactions, message menu and Later on its rows, through the existing toolbar and menu.
- [ ] E2 Threads view: reply box per thread, one draft per thread shared with the thread pane, made only for threads in view.
  Detailed on top of the conversation windows (docs/windows.md).

## Defaults and rulings

- Drafts with files: the files stay in the box, only the text is saved.
