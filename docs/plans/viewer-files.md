# Viewer and files (piece 24, #136)

Branch `viewer-files`. One commit per task. Deleted in the last commit before landing. Rulings below settle small questions; anything else: smallest sensible default, noted in docs/review-later.md.

## Out of scope
External share links, file sections, alt text reminders, editing the description of a file already sent (no documented call), text and PDF files in the picture sequence.

## Task 1: user choices survive a cache version bump (#136). Model: opus
- `crates/store/src/schema.rs`: `prefs` holds local choices (`sync/sidebar_filter.rs`, `sync/side_choices.rs`, `sync/closed_dms.rs`, `sync/vip.rs`). Default: make a table with user choices KEPT as it is, same shape, `CREATE TABLE IF NOT EXISTS`, so nothing has to be migrated and today's data survives this change too. Check `collapsed`, `recents`, `searches`, `muted`, `sections` and every other table: what Slack can give back may drop, what only this computer knows may not.
- Server-derived rows inside a kept table must still be refreshed or harmless when old.
- Tests: a table classification test (every table in the opened database is listed as Kept with its reason or Disposable with its reason; an unlisted one fails and says to classify it); choices written through the real sync code survive a version change; a database of today's version keeps its filters when opened by the new code.

## Task 2: previous and next in the viewer
User goal: look through the pictures of a conversation without closing the viewer.
- 2a, core (`slack-core`, new module `gallery.rs`): the sequence of pictures and videos of a list of rows (conversation, thread) or file items (Files view, channel files tab), in listed order, all that the viewer opens as Picture or Video (also link and block pictures, also folded ones); identity is channel, ts, file and picture key, not a position. Place ("3 of 7": counts what is loaded), previous, next, the one neighbour each way to fetch ahead, whether to ask for older ones. The place follows the item when older rows load or a new message comes; the shown item deleted: the existing viewer rule for a deleted file holds, and next/previous go to what stood beside it.
- Opened from another view (Unreads, Threads, Activity, search, Later): the sequence is that message's own pictures.
- At the start of the list with older ones to load: Previous stays enabled, asks once through the list's own load-older command, shows it is loading, and goes on when a picture arrives; keeps asking page by page only while the user waits on it, at most 5 pages per press, then stays put and enabled. Nothing older, failure or offline: disabled at the true start; a failure re-enables. Files view: its paging goes at the end, so the same rule holds for Next there.
- 2b, app (`ui/viewer`): round buttons at the sides, vertically centred, with the viewer's control fade; hidden when the sequence has one item; disabled at the ends (no wrap). Count in the header by the subtitle. Left and Right keys (videos too, unless the clip's own control has focus and uses them; then the clip wins); PDFs keep their page keys and have no side buttons. New item: zoom and turn reset, a playing clip stops. Crossfade by a motion token through `ui/switcher.rs`, instant with reduce motion; never blank: the inline preview draws until the full image is there. Announces "name, 3 of 7". Focus stays on the pressed button (moves to the panel when it becomes disabled). Closing: the matched zoom goes to the thumbnail of the picture now shown when it is on screen, otherwise fade; focus returns to that thumbnail when it exists on screen, otherwise to what opened the viewer.
- Fetch ahead uses the existing media cache, one each way, videos: the still only.
- Tests: core order, place, load-older, deletion; app: keys, buttons, zoom reset, clip stops, close on another picture, names and focus, one item has no buttons, PDF keys unchanged.

## Task 3: Download all
- Message menu item "Download all" and a button at the files (by the group of files, same reveal as the file hover actions, keyboard reachable) for a message with 2 or more downloadable files. Files already downloaded and still on disk are not saved twice.
- Core command downloads them one after another or with the existing limit, same naming and duplicate rules as a single download (`media/download.rs`), no clash between two files of the same name in one batch. One result toast for the batch: "3 files saved", "2 files saved. Could not save plan.pdf", with at most 2 names then "and n more". No toast per file. The per-file state (running, done, failed, retry) still updates. Disabled when `can_download` is false or while the batch runs.
- The files deleted meanwhile count as failed. Workspace switch or sign-out: no toast in the wrong workspace.

## Task 4: name, description, order before sending. Model: opus
- Documented fields only: `alt_txt` of `files.getUploadURLExternal` (max 1000 characters, images only) and `title` of `files.completeUploadExternal`. Order: the order of the `files` array.
- Uploads start when a file is attached, before any description. So saving a changed description uploads that one file again with `alt_txt`; the first upload is never completed and Slack drops it. No new upload when the description is unchanged. A name change only changes the title. Send while it re-uploads waits, as for any running upload.
- Core: commands to edit a pending file (name, description) and to move it (by local id, to a place); names trimmed, an empty name falls back to the file name, extension kept when the user removes it. The limit counts characters. Not while a send is running. Snippets and recordings: name and description only where the flow passes them; otherwise the control is not there.
- App: an Edit button on each tile opens a dialog in the look of the other form modals: a thumbnail, "File name", and for pictures "Description" with a hint and a count near the limit. Enter saves in the name field, Esc cancels, focus returns to the tile's button. Reorder by dragging a tile (reuse `ui/arrange_drag.rs` when it fits) with a drop line, and by keyboard: on a focused tile Option+Left/Right (Alt elsewhere) moves it, focus follows, announces "plan.pdf, 2 of 4". The Edit dialog or tile label says how. A tile with a description shows a small "ALT" mark.
- Received: `alt_txt` parsed in `slack-api`, stored in `FileRecord` (check how the message JSON is cached: a schema change needs a version bump, now safe through task 1, or an additive field that needs none), and used as the picture's accessible name in messages, files list and viewer; with none the name as now.
- `file_change` or an edited description from Slack updates it if files are refreshed already.
- Tests: mock server sees `alt_txt` and title and order, re-upload only on a changed description, limit, reorder, drag and keys, accessible names, broadcast thread path keeps order.

## Task 5: delete your own file. Model: opus
- Only for files whose uploader is the signed-in user. Items "Delete file..." in the file's menu (message files, Files view, channel files, viewer menu), in the danger look of Delete message, with the same confirm dialog (shows the file name; says it is removed for everyone).
- Message with only this file and no text: Slack then shows a tombstone or removes the message; we follow what the existing `file_deleted` handling draws. Optimistic: row and lists update at once, restored in place when `files.delete` fails, with a toast in the words of the other write failures. `file_deleted` / `file_not_found` count as done. The gateway echo changes nothing twice. A refetch during the write must not bring the file back.
- Open viewer on the file: moves to its neighbour, or closes when alone. A downloaded copy on disk stays.
- Tests: optimistic, refusal restores place, already gone, echo, only own files, viewer.

## Every task
Demo data for its cases (invented names, generated pictures), snaps light and dark in the scratchpad `viewer-files-<task>-<light|dark>.png`, a line in docs/live-testing.md for what only a real account proves, README and docs/review-later.md where they fit.

## Status
- [x] 1
- [ ] 2a
- [ ] 2b
- [ ] 3
- [ ] 4
- [ ] 5
- [ ] review, fixes
- [ ] land

## Rulings and defaults
- Task 1: `prefs`, `collapsed`, `recents` and `searches` became kept tables, `VERSION` stays 22. Slack's values in `prefs` (sort, VIPs, `sidebar_behavior`) are kept too: each sync writes over them. A later bump needs no work for choices; a new table must be listed in `schema.rs` as `KEPT` or `DISPOSABLE`.
