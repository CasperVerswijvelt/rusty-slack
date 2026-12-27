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
- [ ] D2 messages in the wild. `Model: opus`. After D1. crates/core (rows, view, richtext,
  content_records), slack-api blocks/attachments, app drawing only if needed. Empty `text`: words from
  rich_text. Unknown block: its own text or the message's fallback text, never nothing. Attachment
  fallback beside text, files in attachments, all `message_blocks`. Files: hidden_by_limit,
  access_denied, tombstone, no url: a line that says so. Bot without user: bot_profile name, username,
  then "App", never a raw id. Deleted, external and unknown users: a name or "Unknown user".
  A row with nothing to show says "This message has no text the app can show." with the way to open it in Slack if there is one.
  One unreadable cached row does not lose the page.
- [ ] W1 refused writes, words and typed text. crates/core/src/sync, crates/app/src/ui dialogs. One
  table code -> plain sentence, used by every write and by `user_message`; no raw code in front
  of the user except in brackets for an unknown one. A failed message row says why. Text typed in the status
  dialog, topic and description, section name, bookmark, people to add and keywords comes
  back when the form is opened again after a refusal.
- [ ] W2 undo order. `Model: opus`. Topic/purpose, activity marks, pins, saved, unfurl hide,
  mute, reactions: two quick changes with refusals and late answers in any order end on what Slack last
  took. One shared helper (reuse the layered one in notify or status).

Landing 1 after review.

## Step 2: failures

- [ ] F1 requests. `Model: opus`. slack-api client, core sync/users. One pause per workspace and
  method after a 429, shared by all calls; Retry-After missing, date, huge; writes keep their row. User
  lookups: one request per id at a time, unknown ids remembered as failed for a while, paced under
  Slack's limit, names appear as they come and the app is ready before they are all there. Repeats
  on start, channel switch and reconnect removed. Test counts requests per case.
- [ ] F2 session, socket, time. `Model: opus`. All session-ending codes; a workspace that
  ended says so with several workspaces, with a way to sign in again; typed text and queue stay. Wake
  (wall clock ran ahead of the monotonic one) reconnects at once. A long gap refetches the
  conversation list. Upgrade 429 honours Retry-After. A wrong clock: a pending message stays last, the
  posted check uses Slack's times. Bad characters in the `d` cookie do not panic.
- [ ] F3 nothing sent twice, nothing lost. `Model: opus`. "Send now" of a scheduled one, file sends
  after a lost answer: check before sending again. Broken cache: put aside (kept, not deleted), a new
  one made, what can be read of drafts, unsent and choices carried over. Disk full or read-only: said at
  once, also offline; typed text stays in memory and is written when there is room. Read marks survive a failed call.

Landing 2 after review.

## Step 3: size

- [ ] S1 measure. bench size XL (20,000 joined, 50,000 users, 5,000 emoji, 1,000 unread), a demo
  parameter for joined conversations and emoji, frame times for sidebar, Cmd+K, # and :, picker,
  browser, Unreads, a 40,000 character message, a 5,000 line code block.
- [ ] S2 fix what a user would feel (over about 16 ms per key, event or frame, 100 ms per opening).
  Suspects: sidebar draws every row; `jump_items` cloned per view; autocomplete rebuilt per presence
  event; Unreads N x C lookup; channel browser stops at 3,000 of 20,000 and must say or search further.
- [ ] Closing review (correctness), README if features changed, delete this file, land.

## Log
