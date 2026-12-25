# dm-notices

Deleted before landing. Casper is on vacation: take the default here, log it in docs/review-later.md.
Out of scope: "Notify anyway", polling people, thread and group DM notices, failed uploads of files.

## Task 1. A failed message is never lost (#135). Model: opus
Files: core `sync/writes.rs`, `drafts.rs`, `drafts_view.rs`, `model/messages.rs`, startup load; store `schema.rs`, `lib.rs`.
- An outbox table in the store, `CREATE TABLE IF NOT EXISTS` like `status_recents`, kept over a version bump, one row per send
  not confirmed: id, channel, thread root, text, broadcast, blocks and GIFs as JSON, client_msg_id, time. No token, no cookie.
- Written when the message is submitted, before its box can be typed in again and lost. Goes when Slack has the message
  (answer or echo), when it is handed back to the box, and when the person deletes the failed row.
- At start each row left becomes a failed row in its conversation or thread, with the normal Retry and Delete. A retry sends the
  same client_msg_id. When history shows a message with that client_msg_id, the row goes instead (it was sent).
- Its text shows in one place only: the draft of the same send goes when the outbox has it. Text typed after the send stays the draft.
- Failed store write: the old behaviour (draft kept), never less.
- Sign-out and account switch: outbox follows the drafts table exactly.
- A failed message is findable: it already shows in its conversation. Default: not also listed in Drafts & sent.
- A GIF-only draft of an archived channel is listed in Drafts, with a label for the GIF.
Tests (core): failed send, type on, restart: both survive, box has the new text; same in a thread; quit with the send in flight;
retry after restart posts once and clears the row; delete after restart stays deleted; history with the client_msg_id drops the row;
sign-out clears; schema bump keeps; GIF-only archived draft is listed.

## Task 2. Notice above the box of a one-to-one DM. Model: opus
Files: slack-api `dnd.info` with `user`, `dnd_updated_user` event; core new `dm_notice.rs`, `source.rs`, `status.rs` reuse, `realtime.rs`, open path;
app new `ui/dm_notice.rs`, one call in the composer area. Demo in core `demo/`.
- `ViewState.dm_notice: Option<DmNotice>`, drawn as given: icon or emoji, text, full label. One notice, first that applies:
  1. away status (emoji palm_tree, face_with_thermometer or no_entry, live, with or without an end): "Mia: Vacationing · Until Friday"
  2. notifications paused: "Mia has paused notifications until 17:00", without a known end "Mia has paused notifications"
  3. any other live status with an end time: "Mia: In a meeting · Until 15:30"
  Name by the person's name setting, time in the reader's zone and clock, through the existing helpers.
- None for: group DMs, channels, threads, yourself, bots and apps, deactivated people, archived.
- Status from the user record the app has. Pause from one `dnd.info {user}` when the DM opens, and once after a reconnect for the open DM.
  `dnd_updated_user` for the open DM's person applies at once; for anyone else it is dropped in O(1). An event newer than a running
  answer wins; an answer for a DM left meanwhile is dropped. Failed or missing: no pause notice, no toast, no retry.
- Paused = snooze on with end 0/absent or later than now, or dnd_enabled and start <= now < end. A window that starts later shows at its start.
  One timer for the next start or end, through the existing expiry wake. No re-read at the end.
- App: quiet one line, existing tokens, ellipsis when narrow with the full text in the label and tooltip helper. Role and name for
  screen readers; announced politely once per notice per DM opening, not on redraw, through the announce path. Enters and leaves with
  existing motion tokens, reduce motion respected; known when the DM opens means there at the first frame, no motion. At the bottom the newest message
  stays wholly visible; scrolled up, the rows on screen do not move.
Tests: core table of the cases and priorities, future window, end passes without a restart, late answer after event, answer for a left DM, failure,
event of a stranger does nothing, reconnect re-reads once; api fixture tests; app: shows and leaves, list position kept in both scroll states,
announced once, contrast by an existing rule test if one lists pairs.

## Task 3. A public channel opens as a preview. Sonnet
Files: app `channel_browser.rs`, `search_results.rs`, link and mention press, jump; core `sync/channels.rs`, `join_bar.rs`, open path.
- Pressing a row (or Enter on it) in the browser for a channel you are not in closes the browser and opens it: messages, and the Join bar in place of the box
  from the first frame (the list already says you are not a member, no flash of a message box). No `conversations.join`, no mark-as-read call, no sidebar row.
- Only "Join" on the row and "Join channel" in the bar join. The row's Join button joins and opens as now, reachable by keyboard.
- Search channel results: the row opens the preview (now it does nothing), Join stays. #channel links, mentions and Cmd+K: same, if any joins on press. `/join` still joins.
- Private and archived channels as now. Row label for a screen reader says what the press does.
Tests: core: opening a not joined channel posts no join and no mark, bar in the first published view; app: row press and Enter preview, Join button joins,
search row previews, joined row opens as before.

## Shared
Demo shows each case with invented names. Snaps light and dark. docs/live-testing.md lines, README feature list, docs/review-later.md defaults.

## Rulings after the plan review
- [x] Task 1, commit 84d9728d.
- [x] Task 2: snooze fields of someone else may be missing (docs/reference/slack-web-api.md:366): read them when present, else the window only; a line in
  docs/live-testing.md. Announce with `tx.announce(.., Polite)` from the app keyed by (team, channel, notice), not `ctx.announce`.
  First `Connected` at startup causes no second read. Away status without text: "Vacationing", "Out sick" or "Out of office" by emoji. Pause on another day: the day
  logic of `paused_label`. Slackbot counts as an app. Order above the box: scheduled note, then notice.
- [x] Task 3: links and Cmd+K do not join today, so nothing changes there. The preview goes through `Command::OpenLinked`, which knows membership before its first
  publish. `BrowserRow::spoken` says what the press does. Pressing Join never also previews. A search message hit in a channel you are not in shows
  the box until membership is known: fix when small, else note it.

## Fix wave (reviews: task 1 A, task 2 B)
- [x] 1a hand-back stores the text before its outbox row goes; 1b a text plus GIF row of an unknown conversation keeps both; 1c the text of a send with
  files survives a quit (as a draft, joined after what is there); 1d after a restart a failed message is findable in Drafts & sent.
- [ ] 2a announce the notice only while its DM is on screen, and then; 2b "told" is keyed on the notice, not its words; 2c a failed first read is
  read again on the next Connected.
