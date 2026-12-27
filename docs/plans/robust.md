# Robustness pass

Goal: real Slack answers, failures and sizes that differ from the demo never make a list, message or
typed text vanish. Branch `robust`, second worktree `robust-b` (branch `robust-b`) for parallel work.

Out: new Slack methods, switching on anything off for real accounts, new screens.

Decide yourself: names, exact copy (plain, short), file split. Unsettled product question: smallest
reversible default, one line in docs/review-later.md. Only a real account can tell: docs/live-testing.md.

## Step 1: nothing vanishes

- [x] D1 decoding. `Model: opus`. crates/slack-api/src (types, methods, gateway, client envelope).
  Shared lenient field readers used by every response and event. Required only: what identifies the
  item (channel id, message ts, user id). A bad item drops alone; a bad field falls back alone. PHP
  habits (`[]` for an object, `{}` for a list, "" or false for an object, 0/1 for a bool, numbers as strings, a
  numeric ts) are read. A post Slack accepted is a success whatever its body. A dropped item or frame
  writes one line to stderr per distinct place (method or event, field path, expected and found kind,
  never a value), through one function. Test: a generated one in slack-api, table fixture -> reader,
  a fixture without a row fails; mutations remove, null, retype, unknown type, bogus list item; it
  compares surviving items and other fields with the baseline against a short list of accepted
  losses. Fixtures for events and the methods without one (documented shapes, invented names).
- [x] D2 messages in the wild. `Model: opus`. After D1. crates/core (rows, view, richtext,
  content_records), slack-api blocks/attachments, app drawing only if needed. Empty `text`: words from
  rich_text. Unknown block: its own text or the message's fallback text, never nothing. Attachment
  fallback beside text, files in attachments, all `message_blocks`. Files: hidden_by_limit,
  access_denied, tombstone, no url: a line that says so. Bot without user: bot_profile name, username,
  then "App", never a raw id. Deleted, external and unknown users: a name or "Unknown user".
  A row with nothing to show says "This message can't be shown here." with the way to open it in Slack if there is one.
  One unreadable cached row does not lose the page.
- [x] W1 refused writes, words and typed text. crates/core/src/sync, crates/app/src/ui dialogs. One
  table code -> plain sentence, used by every write and by `user_message`; no raw code in front
  of the user except in brackets for an unknown one. A failed message row says why. Text typed in the status
  dialog, topic and description, section name, bookmark, people to add and keywords comes
  back when the form is opened again after a refusal.
- [x] W2 undo order. `Model: opus`. Topic/purpose, activity marks, pins, saved, unfurl hide,
  mute, reactions: two quick changes with refusals and late answers in any order end on what Slack last
  took. One shared helper (reuse the layered one in notify or status).

Landing 1 after review.

## Step 2: failures

- [x] F1 requests. `Model: opus`. slack-api client, core sync/users. One pause per workspace and
  method after a 429, shared by all calls; Retry-After missing, date, huge; writes keep their row. User
  lookups: one request per id at a time, unknown ids remembered as failed for a while, paced under
  Slack's limit, names appear as they come and the app is ready before they are all there. Repeats
  on start, channel switch and reconnect removed. Test counts requests per case.
- [x] F2 session, socket, time. `Model: opus`. All session-ending codes; a workspace that
  ended says so with several workspaces, with a way to sign in again; typed text and queue stay. Wake
  (wall clock ran ahead of the monotonic one) reconnects at once. A long gap refetches the
  conversation list. Upgrade 429 honours Retry-After. A wrong clock: a pending message stays last, the
  posted check uses Slack's times. Bad characters in the `d` cookie do not panic.
- [x] F3 nothing sent twice, nothing lost. `Model: opus`. "Send now" of a scheduled one, file sends
  after a lost answer: check before sending again. Broken cache: put aside (kept, not deleted), a new
  one made, what can be read of drafts, unsent and choices carried over. Disk full or read-only: said at
  once, also offline; typed text stays in memory and is written when there is room. Read marks survive a failed call.

Landing 2 after review.

## Step 3: size

- [x] S1 measure. bench size XL (20,000 joined, 50,000 users, 5,000 emoji, 1,000 unread), a demo
  parameter for joined conversations and emoji, frame times for sidebar, Cmd+K, # and :, picker,
  browser, Unreads, a 40,000 character message, a 5,000 line code block.
- [x] S2 fix what a user would feel (over about 16 ms per key, event or frame, 100 ms per opening).
  Suspects: sidebar draws every row; `jump_items` cloned per view; autocomplete rebuilt per presence
  event; Unreads N x C lookup; channel browser stops at 3,000 of 20,000 and must say or search further.
- [ ] Closing review (correctness), README if features changed, delete this file, land.

## Log

- D1 done (e0a82eec).
- F1 and F2 review fixes done (131d03b6).
- F3 done: broken, full and read-only cache, lost answers of files, text, scheduled ones and read marks.

## Rulings from the plan review (they win over the task text above)

W1
- Refusals of edits, deletes and reactions go through `write_failed` (core sync/toast.rs), not `ctx.fail`, which turns one refusal into a workspace error. `fail` stays for auth and store errors.
- Words: a shared table with a "what" argument and overrides per write. Reuse and fold in sync/channel_admin.rs:39, scheduled.rs:169, bookmarks.rs:204, details.rs:613, channels.rs:433, `save_error` (profile/edit.rs:328).
- The bookmark form already stays open with the reason; leave it. Same for refused message edits (failed_edits.rs).
- Refused text: core memory, by form and target, newest attempt only, dropped on success, cancel or sign-out. Toast only, the form never opens by itself. `keywords_view_taken` (app prefs/notifications.rs:70) replaces the field after a refusal: save the text first.
- The reason on a failed row is not stored: after a restart it says "Not sent". review-later.md:739 (msg_too_long) is superseded, update it; :521 (archived goes back to the box) stands.

W2
- Mute and preferences are already right (`LocalChanges`, `pref_turn`): leave them.
- One call in flight per key, then the last wish; generalise `PendingEdits` (core pending_edits.rs:84: confirmed, pending, as_of). An event during a pending write updates the confirmed value. A lost answer is not a refusal: reread. `already_pinned`, `no_reaction` and the like count as taken. An add already sent is never cancelled by coalescing.
- Hiding a preview renumbers the rest: resolve the id by `from_url` just before sending.

D2
- Name order: `username`, `bot_profile.name`, bots.info already known, "App". Attachment `fallback` only when the attachment draws nothing else. The placeholder only for messages Slack shows; rows hidden on purpose (core model/mod.rs:409) stay hidden.
- `BlockRecord::Other` is a unit variant in cached JSON: add a new variant or bump VERSION (drops the cache but not the kept tables). Only known text keys of unknown blocks, never raw JSON on screen. `files_deleted` means tombstones only (hidden_files.rs): a separate mark for limited files.

F1
- Missing or odd Retry-After: 1 s, doubling to 30 s. A date is read against the answer's own `Date`. Up to 60 s is waited, more fails at once with the time left; a remembered pause is at most 1 h. Waiters are let go one by one. Posts keep their order and stop at sign-out. Slash commands are never resent (review-later.md:492). A preference write must not hold `pref_turn` while it waits long. Update review-later.md:470.
- Only `user_not_found` and `user_not_visible` are remembered, 10 minutes, cleared by a user event.
- Reuse user_refresh.rs, sync/reread.rs:14, spacing in sync/read_marks.rs. The edge API shares the client's 429 code (methods/edge.rs:128 duplicates it).

F2
- First: `fail` overwrites `SignedOut` with a later error (ctx.rs:374). One shared list of session-ending codes (error.rs:80, gateway.rs:38), only unambiguous codes; not no_permission, access_denied, missing_scope, org_login_required.
- Reconnect already refetches counts, history, thread. Missing: one full sync instead of counts after a gap over 10 minutes. Wake: wall time 30 s ahead of a monotonic tick, 0 to 2 s jitter per workspace. Clock: an offset from Slack's `Date` header in memory, used in `now_ts` (writes.rs:20) and `since_now` (recording.rs:557). Upgrade 429 gets its own variant with the wait (slack-api network.rs:188). An ended session never runs the sign-out cleanup. The cookie error prints no value.

F3
- Unsure whether it was sent: say it may have been sent and ask for another press, never resend alone. Recordings and snippets already look first (sync/recording.rs, snippet.rs:210): reuse.
- Broken cache: only SQLITE_CORRUPT or SQLITE_NOTADB. Move `-wal` and `-shm` along, at most one copy, deleted by `delete_cache` and `delete_left_caches` on sign-out. Carry over the KEPT tables row by row before the first write; unsent messages come back as failed rows.
- Disk full: retry every 30 s, one notice per episode. Read marks: keep the wish in memory, send on reconnect, a newer server position wins. Cache and file sends before scheduling (off on real accounts); reschedule and edit after a lost answer reload the list first.

S1, S2
- XL opt in only; its own unread count. The browser already says the list is partial: "Load more" button, no new method. `jump_items` is built on demand, measure callers first. Results in docs/measurements.md before a fix. A virtual sidebar must keep fold motion, drag, reveal, keyboard order and screen reader names. Keep the Unreads group cap.
