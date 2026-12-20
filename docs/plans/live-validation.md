# Plan: validate guessed Slack shapes with slack-live

Branch `fix/live-validation`, worktree `/Users/casper.verswijvelt/rusty-slack-wt/live-validation`, own target dir `target-live/` (CARGO_TARGET_DIR).
Live recordings (redacted only) in the session scratchpad `live/` folder; lost on a new session, so findings are copied into this file.

Rules: slack-live only from the installed binary, never rebuilt; one agent at a time calls it, sequentially; never run the app against the session; never read the app data dir. Budget 500 calls per UTC day.

## Tasks

- [x] T1 Live reads: record shapes of every web-only and undocumented call, plus history/replies ordering, plus gateway recordings (<=150 s). Outputs to scratchpad.
- [x] T2 Self-DM writes: run every write in our client's param format, clean up.
- [x] T3 Compare: recordings vs serde models and parsers in crates/slack-api, crates/core. Findings list below.
- [x] T4 Fix (Model: opus, sync paging): M1, M2, M3, window.rs single call, is_general, bot doc comment; regression tests with synthetic fixtures; docs/reference/slack-web-api.md, docs/review-later.md. Issues are edited at landing.
- [ ] Review (A- or better), then land: rebase on main, `scripts/gate full`, ff main, push main. Delete this file in the landing commit.

## Findings

T1 (done, 2026-12-20):
- History array newest first. Replies: parent first, then replies oldest first.
- `latest=X`: N at or before X; inclusive true includes X. `oldest=X` alone: the N messages right after X (still newest first in the array); inclusive true includes X. Both bounds: newest N of the range, anchored at latest. Replies follow the same rule (no bounds: parent plus newest N replies).
- has_more true with next_cursor whenever more exist.
- chat.scheduledMessages.list: `not_allowed_token_type` with the session token (#53).
- messages.list: empty reply, inconclusive (placeholders inside the message_ids JSON string may not substitute).
- Gateway, 3 x 150 s: only hello, reconnect_url, message/bot_message, pong. Nothing else seen (quiet workspace; tool sends only pings, so no presence subscription).
- bookmarks.list and pins.list in the sampled channel were empty.

T2 (done):
- OK as our client sends them: chat.postMessage with rich_text blocks (bold, link), chat.update, chat.delete, reactions.add/remove, pins.add/remove, saved.add/update/delete (replies carry `item`), conversations.mark, thread reply, reply_broadcast (reply has subtype thread_broadcast and a `root` object), subscriptions.thread.mark read 1/0.
- `client_msg_id` refused by the tool (not Slack), so untested.
- chat.scheduleMessage and chat.scheduledMessages.list: `not_allowed_token_type` with the session token. Our scheduling cannot work as built. The web client likely schedules through drafts.* (web-only): a lasting choice for Casper.
- File upload: our client uses files.getUploadURLExternal + completeUploadExternal; the tool only offers files.upload, so ours is unvalidated.
- Own-write gateway events not captured (needed scheduling).
- Two uploaded test files remain in the file library (tool has no file delete).

T3a (done; full list in scratchpad live/compare-reads.md, summary here):
- M1 high: client.appCommands items have no `is_runnable_from_thread`; types/commands.rs reads false, so core slash/mod.rs refuses every listed command in a thread pane. Fix: missing means true.
- M2 medium: subscriptions.thread.getView has no `unread_replies` key (all sampled threads read). views.rs unread count falls to 0. Fix: when absent, count `latest_replies` with ts > root `last_read`.
- M3: replies with no bounds return parent plus newest N; cursor direction pending T1b. Affects history.rs 1000-reply cap and uploads.rs.
- Jump ordering (phase 3 question): correct. window.rs `after()` and newer paging make one extra empty call each; halving/12-call branches never fire. Fix: one call, newer = has_more.
- Unreads (#31): oldest=last_read, inclusive false, limit 20 gives the oldest 20 after the cursor, as intended. has_more dropped, so more than 20 unread is not signalled (follow-up issue, UI).
- `is_general` exists on userBoot, conversations.list, conversations.info channels; we tell #general apart by name. Fix: read the flag, name as fallback.
- Low: bot messages carry `user`, no `username` (doc comment types.rs:219 wrong); section types `temporary_channels`, `salesforce_records` map to Other (fine); `is_limited` on history ignored (fine).
- Unverifiable: usergroups, pins and bookmarks item fields (empty replies); userBoot/counts/prefs keys hidden by redaction; Activity message bodies (messages.list inconclusive).

T1b (done, self-DM, plain ts):
- Replies no bounds: first page = newest replies, cursor pages older; ascending within a page; parent repeated on every page, on top of limit.
- Replies with oldest + cursor: pages newer but skips replies (r3, r6 lost with limit 2, reproducible). Never page replies with oldest.
- History no bounds: cursor pages older. History with oldest: cursor pages newer. Newest first within a page.

## Budget used

- T1: 104 calls (2026-12-20 UTC)
- T2: 34 calls (total 138)
- T1b: about 35 calls (total about 173)

## Defaults taken

1. M1: a missing `is_runnable_from_thread` counts as true (cost if wrong: a command Slack would refuse in a thread is sent and Slack returns its error).
2. M2: unread replies derived from `latest_replies` newer than `last_read` when `unread_replies` is absent (cost: count capped at the latest_replies length).
3. #37 closed for the shapes it asked; its comment items (section collapse, activity latency, bulkUpdate on smart sections) need Casper or writes outside the self-DM: moved to a new needs-live-slack issue.
4. #12 and #29 stay open: own-write gateway events need writes during a recording, which the tool cannot do in one sequential process.

## Open questions

- LASTING (web-only API): chat.scheduleMessage and chat.scheduledMessages.list return `not_allowed_token_type` for the session token, so scheduling is broken. Recommendation: move scheduling to the web client's drafts.* methods (needs those on the slack-live allowlist to verify, so a tool rebuild with Casper present). Scheduling and #53 paused until he decides.
