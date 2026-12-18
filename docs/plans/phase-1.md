# Phase 1: realtime, writing, threads, reactions

Branch: `feat/phase-1` (worktree `/Users/casper.verswijvelt/rusty-slack-worktrees/phase-1`). Tasks land into it; at close it fast-forwards `main` (merge policy: no PRs during the MVP).

Goal: Rusty Slack becomes usable for daily chat. Messages arrive live, you send, edit and delete your own, threads open in a right pane, reactions show and toggle, reading advances the read cursor with Slack's "New" divider, and scrolling up loads older history. Scrolling is smooth at the display's refresh rate.

## Scope

In:
- T0: scroll smoothness (Casper: "Scrolling feels like it's 30 fps or something, why not smooth?").
- Realtime over the web client gateway: new, changed and deleted messages, thread replies, reactions, read cursor and mention counts, channel joins and leaves. Ping every 10 s, reconnect with backoff, catch up after a reconnect.
- Composer: Enter sends, Shift+Enter new line, Up in an empty field edits your last message inline. Delete your own messages with a confirm.
- Mark read with `conversations.mark`; Esc marks the open conversation read; the "New" divider.
- Thread pane on the right: read and reply, with "Also send to #channel" ("Also send as direct message" in DMs).
- Reactions under messages, toggle on click, add with a searchable picker of standard emoji.
- Older history: reaching the top loads the previous page and keeps the scroll position.
- Demo mode shows every feature, including simulated realtime events.
- Small fixes in code these tasks touch.

Out (phase 2): images, files, avatars, custom emoji (room is left in the emoji model, see rulings), notifications, Cmd+K, drafts, themes, zoom, composer formatting (the strip is drawn disabled). Phase 3: search, multiple workspaces, presence, typing, Windows and Linux.

## Hard constraints (from the feature session)

- Secrets stay in the Keychain and in memory. The gateway URL carries the token: it is never logged, never in an error, Debug or panic text.
- Tests never hit the network. The gateway is tested against a local mock websocket server.
- Agents never write to Casper's real workspace: no sends, edits, deletes, reactions or marks with his session. Agents never run the app with his session.
- `slack-probe` may run read calls and connect to the gateway read-only to record shapes (field names, counts, error codes; never text, names, ids or token), once per need. Anything that reads the Keychain is reported to the feature session before it runs (macOS may prompt Casper). See Open questions.
- Agent runs are headless: `--demo --snap`, Runtime tests. Never a window on Casper's desktop.
- Visual work is checked each round by a fresh critique agent against `reference-shots/` and `docs/reference/slack-ui.md`, never by its builder. Reference shots stay uncommitted.
- Tasks touching `crates/app` run one at a time.
- Agents never set `RUSTY_SLACK_ALLOW_SESSION=1` or `RUSTY_SLACK_ALLOW_WINDOW=1`. App tests use only the demo or a fake source. Note for Casper's live check: with his session the app marks conversations read on its own (D9), which is the intended behaviour.

## Rulings and defaults

Defaults are the smallest reversible choice; Casper can overturn any of them at the phase-close check.

Protocol and data:
- D1. Websocket crate: `tokio-tungstenite` with rustls (no native TLS), added to `slack-api` only. Cost if wrong: one module.
- D2. Gateway URL `wss://wss-primary.slack.com/?token=<xoxc>&gateway_server=<TEAMID>-1&slack_client=desktop&batch_presence_aware=1`, headers `Cookie: d=<d>`, the Safari user agent, `Origin: https://app.slack.com`. Base URL injectable for tests.
- D3. Keepalive: `{"type":"ping","id":n}` every 10 s; no reply for 2 intervals reconnects. Backoff 1 s doubling to 60 s, plus or minus 20% jitter, reset after 30 s connected. `goodbye` or a server close reconnects at once (first attempt without delay). An auth error stops reconnecting and surfaces as signed out.
- D4. Event shapes come from public sources (Slack RTM event docs, wee-slack, slack-mcp-server), parsed leniently: unknown types and fields are ignored, never fatal. A live shape recording waits for Casper (Open question Q1).
- D5. After every (re)connect core refetches `client.counts`, the open conversation's latest page and the open thread, so no event gap is visible.
- D6. Writes use public methods: `chat.postMessage` (plain `text`, `&`, `<`, `>` escaped, no blocks), `chat.update`, `chat.delete`, `conversations.mark`, `reactions.add`/`remove` (`already_reacted` and `no_reaction` count as success), reads `conversations.replies` and `conversations.history` with `latest` for older pages.
- D7. Send is optimistic: a pending row (dimmed) appears at once, becomes the real message on success, and on failure shows "Not sent" with Retry and Remove. The gateway echo of your own message is deduplicated by ts. Edit, delete, reaction and mark are optimistic and revert on error with the existing error banner.
- D8. Mention counting from events between counts refreshes: every message in a DM or group DM counts; in a channel, `<@self>`, `<!channel>`, `<!here>`, `<!everyone>` count. Messages you send never count. `client.counts` after a reconnect overrides.
- D9. Mark read policy (assumption in slack-behaviour.md): conversation open, window focused (if Rune exposes focus; otherwise treated as focused, listed in the task report) and the list at the bottom: core marks the latest ts after 1 s, once per new latest. Esc marks at once. Opening a conversation already at the bottom counts.
- D10. "New" divider: fixed at the read cursor as it was when the conversation opened; sits above the first message newer than it that is not your own; does not move while you read; gone when you leave and come back after the cursor reached the latest. Cursor older than what is loaded: divider at the top of the loaded rows.
- D11. Store schema bumps to 3 (cache resets, per the disposable-cache decision). Thread replies live in the messages table with `thread_ts`; the channel list shows only top-level messages and broadcasts.
- D12. Emoji model: core has one `EmojiRef { name, unicode: Option<String> }` used by `Span::Emoji` and by reactions. Phase 2 resolves custom (and animated) emoji by name to an image source through a lookup, so neither spans nor reactions change shape. A custom name today draws as `:name:` text.

UI:
- D13. Layout and look follow Slack at the app's current 100% build, numbers in `docs/reference/slack-ui.md` (task R adds what is missing). No separate mockup round: the reference shots and slack-ui.md are the spec, checked by the critique agent each round.
- D14. Thread pane: a right pane beside the channel, default width and limits from task R (derived when unsourced), resizable by dragging its edge like the sidebar, closed with its X or Cmd+. Opening is a size change over `MEDIUM`, content fading through (motion.md). Opens from "N replies" and from the hover toolbar's "Reply in thread".
- D15. Message hover toolbar: Add reaction, Reply in thread, and More (menu: Edit message, Delete message, own messages only). Slack's other toolbar items (quick reactions, forward, save) are left out, not drawn disabled. Cost: a visible difference from Slack.
- D16. Inline edit: the row turns into a field with Cancel and Save under it; Enter saves, Shift+Enter new line, Esc cancels. Saving an empty edit opens the delete confirm (Slack does). Delete always confirms in a modal: "Delete message", "Are you sure you want to delete this message? This cannot be undone.", Cancel and Delete.
- D17. Composer: placeholder "Message #name" or "Message <name>"; grows with its text up to 12 lines, then scrolls. Formatting strip and the bottom icons drawn disabled, except the emoji button (opens the picker, inserts `:name:`) and Send (enabled when the text is not blank).
- D18. Auto-focus and auto-scroll (motion rule: Casper's call; defaults taken, listed for him): the composer is focused when a conversation opens, as in Slack; sending your own message jumps the list to the bottom (instant, no animation).
- D19. Reaction pills: emoji and count, your own reactions highlighted with the accent outline and tint (colours from R), an add-reaction pill at the end of a row that has reactions. Picker: a popover with a search field over a grid of standard emoji (the `emojis` crate), filtered in core by shortcode substring, Enter picks the first match, Esc closes. It appears at once and fades out over `SHORT` (motion.md).
- D20. Older history: when the list is within one screen of the top and core says more exists, the app sends `LoadOlder`; rows are prepended with the scroll position kept on the same message. No loading indicator (Slack shows none worth copying). Page size 100.
- D21. Connection state: after 3 s without a gateway connection, a slim banner "Connecting to Slack" uses the existing banner style; it fades out when connected. The 3 s delay lives in core.
- D22. Thread broadcasts show in the channel with a secondary "replied to a thread" line above the body.
- D23. Demo: writes apply locally only. Simulated events every 5 s (seeded, deterministic): a message elsewhere (unread, sometimes a mention), a message in the open channel, a reaction, an edit, a thread reply. `RUSTY_SLACK_DEMO_LIVE=0` turns them off; `scripts/gate` sets it for snaps. Tests drive them with a hidden `Command::DemoTick`.
- D24. Scene snaps for critique: an `#[ignore]` app test `scene_snaps` writes PNGs of named states (composer with text, inline edit, delete confirm, thread open, reactions and picker, divider, connecting banner) in light and dark to the dir in `RUSTY_SLACK_SCENES`. No scene code in the app itself.
- D25. Task merge rule: each parallel task works in its own worktree on `task/<id>` cut from `feat/phase-1`, rebases and fast-forwards `feat/phase-1` to land, then removes its worktree and branch.

From the plan review (defaults taken):
- D26. Edit round trip: core `edit_text(raw: &str) -> String` turns `&amp; &lt; &gt;` back into characters and keeps `<...>` tokens (mentions, channels, links) as they are; saving escapes only bare `&`, `<`, `>` that are not part of such a token. Same encoder for new messages, so a typed `<@U123>` is kept as a mention token.
- D27. Demo is rebuilt in T3a2 as an in-memory `DemoSource: SlackSource` over `Store::open_in_memory()`, driven by the normal `run()` loop; writes are local because the source is local, and demo realtime events (T3d) feed the same event handler as the gateway. `RUSTY_SLACK_DEMO_LIVE` is read by the app's `main.rs` and passed as `Source::Demo { live: bool }`; core never reads the environment.
- D28. Core knows the self user: `Model.self_id` from the cached `WorkspaceRecord.self_user_id` and `auth.test`; demo `UDEMO0`. Used by `is_own`, `mine`, `last_own_ts`, D8.
- D29. Refetches merge, never replace: the model keeps the loaded range per channel and its local rows (pending, failed). A latest-page or reconnect refetch merges into them; older pages and failed rows survive. Failed rows survive channel switches (they hold the user's only copy of the text).
- D30. Store ranges: an older page is stored with `replace_range(channel, recs, from_ts, to_ts)` (deletes strictly inside the fetched range, then inserts). A thread fetch uses `replace_thread(channel, thread_ts, recs)`. Top-level means `thread_ts IS NULL OR thread_ts = ts OR subtype = 'thread_broadcast'`, used by `latest_messages` and `messages_before`.
- D31. Threads load fully: `replies` pages until `has_more` is false, capped at 1000 replies.
- D32. `has_older` is true when the cache holds older top-level rows than the oldest shown, or the last server page for that range said `has_more`.
- D33. The own-message echo is deduplicated in both orders: echo before the `chat.postMessage` response and after. Delete and edit write the store only after Slack confirms; the model is optimistic.
- D34. Gateway transport: `wss://` only, `ws://` refused except to loopback (as `Client::new` does for HTTP). tokio-tungstenite with `default-features = false` and rustls on the `ring` provider, the same as reqwest (no `aws-lc-rs`). Auth failure is an HTTP 401 or 403 at the handshake, or an error frame with an auth code before `hello`; everything else reconnects.
- D35. A1 does not edit `crates/core`; a gap it finds goes to the next core task (T3c runs alongside A1).
- D36. Esc "no menu open" means none of the app's picker, More menu or modal is open (app UI state).
- D37. T0 measures build and layout per frame headless; frame pacing (display link, 120 Hz) is read from Rune's code and reported as a named Rune limit if it caps, since a headless run cannot show it.
- D38. Opening another conversation closes the open thread pane.
- D39. Casper is away (his words: "Even after phase 1, just keep going and take defaults for your decisions, we can then go over them when i get back."). Questions become defaults; each is recorded in `docs/review-later.md` at close, with the deferred live check list.

Decide yourself (implementers): module layout inside a crate, error shapes beyond the listed ones, private helper names, fixture contents, test helper code, colours and spacing that R does not cover (pick the nearest Slack token and say so).

## Open questions

- Q1 (default taken, D39): `slack-probe` is not run against the gateway; nobody is present for a Keychain prompt. It reads the Keychain, so macOS may prompt. Default meanwhile: D4, lenient parsing from public shapes. Cost of waiting: an event whose real shape differs is ignored until fixed. A yes needs a small task first: `slack-probe` has no gateway mode yet (add `--gateway`: connect, read 60 s, print event types, field names and counts, disconnect).

## Tasks

Order and parallelism (D25):
- Wave 1: T0 (app), R (docs), T1a (slack-api), T2 (store) in parallel.
- Wave 2: T1b (slack-api gateway) and T3a1 (core read side) in parallel; then T3a2 (threads, demo source).
- Then T3b (core writes). Then T3c (core realtime, needs T1b) in parallel with A1.
- T3d (demo live, after T3c). App tasks strictly one at a time: A1, A2, A3 (needs T3c, T3d), A4, A5.
- Each app task: build, then a fresh critique agent with the scene snaps, then a fresh fix implementer per round.
- One `my-review` over the whole branch, then the landing step.

### T0. Scroll smoothness
- [x] Done (dbc4257: cause was the unoptimised dev profile; deps now build at opt-level 3; release p95 0.46 ms messages, 0.01 ms sidebar, headless build+layout only; pacing uncapped, CADisplayLink with ProMotion)

Measure frame times scrolling the message list (firehose, 10,000 messages) and the sidebar headless in a release build; find the cause (row rebuilds, text layout per frame, view clone, idle animations, frame cap below 120 Hz); fix it in the repo; name any Rune limit with the file and needed change. Acceptance: scripted benchmark p95 within 8.3 ms per list, numbers in the report. Regression test only if cheap and stable.

### R. Reference numbers for phase 1 visuals
- [x] Done

- Files: `docs/reference/slack-ui.md` (new sections), `docs/reference/slack-behaviour.md` (confirmations only), this plan file's first commit.
- Measure from `reference-shots/thread-dark.png` what is not yet in slack-ui.md (thread header, composer with the "Also send" checkbox row, checkbox size). Source from Slack's web CSS (`a.slack-edge.com` bundles named in slack-ui.md, public, no sign-in) and help pages, else derive and say how: thread side pane default width, min and max; message hover toolbar (size, offset, button size, radius); reaction pill (padding, emoji size, count font, own-reaction outline and fill tokens, add-reaction pill); "New" divider (line colour, label position, font); inline edit field and its buttons; delete confirm modal (width, padding, button styles); emoji picker popover (size, search field, grid cell); composer send button enabled colour; connection banner. Convert to the app's 100% build per the zoom convention in slack-ui.md.
- Acceptance: every item has a number with unit and axis, and a status (measured, sourced with URL, derived with method). No secrets, nothing from Casper's workspace beyond the shots' geometry.

### T1a. slack-api writes and reads for phase 1
- [x] Done
Model: opus

- Files: `crates/slack-api/src/{client,types}.rs`, `crates/slack-api/tests/client.rs`, synthetic fixtures.
- Interface:
  ```rust
  impl Client {
      pub async fn post_message(&self, channel: &str, text: &str, thread_ts: Option<&str>, reply_broadcast: bool) -> Result<Message>; // chat.postMessage, returns the posted message
      pub async fn update_message(&self, channel: &str, ts: &str, text: &str) -> Result<()>;   // chat.update
      pub async fn delete_message(&self, channel: &str, ts: &str) -> Result<()>;               // chat.delete
      pub async fn mark(&self, channel: &str, ts: &str) -> Result<()>;                         // conversations.mark
      pub async fn add_reaction(&self, channel: &str, ts: &str, name: &str) -> Result<()>;     // already_reacted is Ok
      pub async fn remove_reaction(&self, channel: &str, ts: &str, name: &str) -> Result<()>;  // no_reaction is Ok
      pub async fn replies(&self, channel: &str, ts: &str, limit: u32, cursor: Option<&str>) -> Result<HistoryPage>; // conversations.replies
      pub async fn history_before(&self, channel: &str, latest: &str, limit: u32) -> Result<HistoryPage>; // conversations.history, latest, inclusive=false
  }
  pub struct Reaction { pub name: String, pub count: u32, pub users: Vec<String> }
  // Message gains: reactions: Vec<Reaction>, latest_reply: Option<String>, and keeps thread_ts, reply_count.
  ```
- `post_message` returns the reply's `message` with its `ts` taken from the reply's top-level `ts` when `message.ts` is missing.
- Tests: `post_message_sends_channel_text_and_thread_fields`, `post_message_returns_posted_message`, `post_message_takes_ts_from_reply_when_message_lacks_it`, `update_and_delete_send_channel_and_ts`, `mark_sends_channel_and_ts`, `add_reaction_already_reacted_is_ok`, `remove_reaction_no_reaction_is_ok`, `replies_parse_parent_and_replies`, `history_before_sends_latest_and_not_inclusive`, `message_parses_reactions_and_latest_reply`.
- Acceptance: tests green against wiremock; no network; existing redaction test still covers the new methods.

### T2. Store for threads, reactions, read cursor, older pages
- [x] Done

- Files: `crates/store/src/{lib,schema,records}.rs`, `crates/store/tests/store.rs`.
- Interface: `MessageRecord` gains `thread_ts: Option<String>`, `latest_reply: Option<String>`, `reactions: Vec<ReactionRecord { name, count: u32, users: Vec<String> }>` (JSON text column). `ConversationRecord` gains `last_read: Option<String>`. `VERSION = 3`. New: `messages_before(channel, before_ts, limit) -> Vec<MessageRecord>` (oldest first), `thread_messages(channel, thread_ts) -> Vec<MessageRecord>` (parent then replies, oldest first), `delete_message(channel, ts)`, `set_last_read(channel, ts)`. `latest_messages` and `messages_before` return top-level rows only (D30). `replace_messages` never deletes thread replies. `replace_range(channel, recs, from_ts, to_ts)` and `replace_thread(channel, thread_ts, recs)` (D30).
- Tests: `schema_v2_cache_resets_to_v3`, `latest_messages_excludes_thread_replies_but_keeps_parents_and_broadcasts`, `messages_before_returns_older_page_oldest_first`, `thread_messages_returns_parent_and_replies_in_order`, `reactions_roundtrip` (a name with `+` and `-`, such as `+1` and `-1`), `last_read_roundtrip`, `delete_message_removes_row`, `replace_messages_keeps_thread_replies`, `replace_range_keeps_newer_and_older_rows`, `replace_thread_drops_replies_deleted_elsewhere`.
- Acceptance: tests green; no secret fields. Sonnet: the cache is disposable (version bump, no migration).

### T1b. Realtime gateway client
- [x] Done
Model: opus

- Files: `Cargo.toml` (workspace dep `tokio-tungstenite`, rustls), `crates/slack-api/Cargo.toml`, `crates/slack-api/src/gateway.rs` (+ `gateway/events.rs` if useful), `crates/slack-api/tests/gateway.rs`, `docs/decisions.md` (one line: realtime over the web client gateway, D2 and D3).
- Interface:
  ```rust
  pub struct GatewayConfig { pub base: Url, pub team_id: String, pub ping_every: Duration, pub backoff_initial: Duration, pub backoff_max: Duration }
  impl GatewayConfig { pub fn new(team_id: &str) -> Self; } // production defaults (D2, D3)
  pub fn connect(session: Session, config: GatewayConfig, user_agent: &str) -> Gateway; // spawns on the current tokio runtime
  pub struct Gateway { /* mpsc receiver + shutdown */ }
  impl Gateway { pub async fn next(&mut self) -> Option<GatewayEvent>; pub fn shutdown(self); }
  pub enum GatewayEvent { Connected, Disconnected { retry_in: Duration }, AuthFailed, Event(Event) }
  pub enum Event {
      Message { channel: String, message: Message },                 // includes thread replies and broadcasts
      MessageChanged { channel: String, message: Message },          // message_changed and message_replied (parent update)
      MessageDeleted { channel: String, ts: String },
      ReactionAdded { channel: String, ts: String, name: String, user: String },
      ReactionRemoved { channel: String, ts: String, name: String, user: String },
      Marked { channel: String, ts: String, unread_count: Option<u32>, mention_count: Option<u32> }, // channel/im/group/mpim_marked
      Joined { conversation: Conversation }, Left { channel: String },
      Unknown,
  }
  ```
  The token is percent-encoded into the URL in one private function; the URL and request are never in Debug, Display or errors.
- Tests (local mock websocket server on 127.0.0.1): `connects_with_token_query_cookie_and_gateway_params`, `sends_ping_every_interval`, `reconnects_with_backoff_after_close`, `reconnects_when_pongs_stop`, `goodbye_reconnects_at_once`, `auth_failure_stops_reconnecting`, `parses_message_events_and_subtypes`, `parses_reaction_marked_joined_left_events`, `unknown_event_is_ignored`, `gateway_debug_and_errors_never_contain_token_or_cookie`, `plain_ws_refused_except_loopback`, `tls_connector_builds_with_ring` (builds the real rustls connector, no connect), `handshake_401_is_auth_failure`. Transport and auth rules: D34. Short intervals in tests (config fields).
- Acceptance: tests green, no network, deterministic (no wall-clock sleeps longer than the configured test intervals).

### T3a1. Core read side: self id, rows, divider, older pages
- [x] Done
Model: opus

- Files: `crates/core/src/{sync,model,view,mrkdwn,source,lib}.rs`, `crates/core/tests/{core,sync}.rs`, the app's `Span::Emoji` match only.
- Interface:
  - `Model.self_id` (D28).
  - `pub struct EmojiRef { pub name: String, pub unicode: Option<String> }`; `Span::Emoji(EmojiRef)` (D12).
  - `MessageRow` gains `reactions: Vec<ReactionRow { emoji: EmojiRef, count: u32, mine: bool }>`, `is_own: bool`, `broadcast: bool`, `new_divider: bool`, `send_state: SendState { Sent, Pending, Failed }` (T3b sets non-Sent).
  - `ViewState` gains `has_older: bool` (D32), `last_own_ts: Option<String>`, `composer_placeholder: String`.
  - `Command::LoadOlder`. `SlackSource` gains `history_before` (T1a). Sync stores `last_read` from userBoot and counts (T2). Loaded range per channel and merge-not-replace (D29, D30).
- Tests: `older_page_prepends_and_tracks_has_older`, `load_older_without_more_is_noop`, `refetch_latest_keeps_older_pages`, `new_divider_sits_before_first_unread_message`, `new_divider_skips_own_messages`, `new_divider_stays_fixed_while_cursor_advances`, `new_divider_gone_after_reopen_when_caught_up`, `divider_at_top_when_cursor_older_than_loaded`, `reaction_rows_mark_mine`, `span_and_reaction_share_emoji_ref`, `placeholder_names_channel_or_person`, `self_id_loaded_from_cache_and_auth_test`.
- Acceptance: tests green; the app still builds.

### T3a2. Core threads and the demo source
- [x] Done
Model: opus

- Files: `crates/core/src/{sync,model,view,source,demo}.rs`, `crates/core/tests/{core,sync}.rs`, `crates/app/src/main.rs` (pass `Source::Demo { live }` only).
- Interface:
  - `ViewState` gains `thread: Option<ThreadView { channel, root_ts, title, rows: Vec<MessageRow>, broadcast_label: String, last_own_ts: Option<String> }>`.
  - `Command::{OpenThread { channel: String, ts: String }, CloseThread}`. `SlackSource` gains `replies` (T1a); full paging (D31); `replace_thread` (D30).
  - Demo rebuilt as `DemoSource` (D27) with threads with replies for messages with a reply count, reactions on some messages (some yours), `last_read` for unread conversations so the divider shows, a few pages of older history in a small channel.
- Tests: `open_thread_fetches_replies_and_publishes_thread_view`, `thread_pages_until_done_capped_at_1000`, `thread_rows_group_like_channel_rows`, `broadcast_label_for_channel_and_dm`, `demo_runs_through_the_normal_loop`, `demo_thread_has_replies`, `demo_shows_divider_and_reactions`.
- Acceptance: tests green; demo snaps unchanged in look apart from the new data (reactions, reply counts) and still pass `scripts/check-snap`.

### T3b. Core writes and mark read
- [x] Done
Model: opus

- Files: `crates/core/src/{sync,model,view,source,demo}.rs` (+ `compose.rs` for outgoing text), `crates/core/tests/sync.rs`.
- Interface: `SlackSource` gains `post_message`, `update_message`, `delete_message`, `mark`, `add_reaction`, `remove_reaction`. Commands: `Send { channel, thread_ts: Option<String>, text, broadcast: bool }`, `Edit { channel, ts, text }`, `Delete { channel, ts }`, `ToggleReaction { channel, ts, name }`, `MarkRead { channel }`, `ViewedLatest { channel }`, `RetrySend { local_id }`, `DiscardFailed { local_id }`. `pub fn encode_outgoing(text: &str) -> Option<String>` (trims, escapes bare `& < >` outside `<...>` tokens, `None` when blank) and `pub fn edit_text(raw: &str) -> String` (D26). Merge rules D29, D33. `pub fn search_emoji(query: &str, limit: usize) -> Vec<EmojiRef>` for the picker (D19). Demo applies every write locally (D23) and never calls a source.
- Tests: `send_shows_pending_then_sent_row`, `send_failure_marks_failed_and_retry_resends`, `discard_failed_removes_row`, `encode_outgoing_escapes_and_trims`, `blank_text_is_not_sent`, `thread_reply_with_broadcast_passes_reply_broadcast`, `edit_updates_row_and_reverts_on_error`, `delete_removes_row_and_restores_on_error`, `toggle_reaction_adds_then_removes_own`, `mark_read_marks_latest_and_clears_unread`, `viewed_latest_marks_once_after_delay`, `viewed_latest_skips_when_already_read`, `last_own_ts_is_latest_own_sent_message`, `search_emoji_matches_shortcode_substring`, `demo_writes_apply_locally`, `edit_roundtrip_keeps_mentions_links_and_entities`, `failed_send_survives_channel_switch`, `delete_writes_store_only_after_success`.
- Acceptance: tests green with the fake source; no write reaches a source in demo.

### T3c. Core realtime
- [x] Done (handler `realtime::handle_event`; publishes coalesced per burst, view with the 10,000-message firehose open 9.9 ms release)
Model: opus

- Files: `crates/core/src/{sync,model,source}.rs` (+ `realtime.rs`), `crates/core/tests/realtime.rs`.
- Interface: a `Realtime` seam core reads events from (production: `slack_api::gateway::connect`; tests: a channel-fed fake). `ViewState` gains `connecting_banner: bool` (D21). Events update model, store and view (D5, D7 echo dedupe, D8).
- Tests: `new_message_in_open_channel_appends_row`, `new_message_elsewhere_marks_unread`, `dm_message_counts_as_mention`, `channel_message_with_self_mention_counts_mention`, `own_echo_before_response_does_not_duplicate`, `own_echo_after_response_does_not_duplicate`, `thread_reply_without_broadcast_does_not_mark_channel_unread`, `message_in_open_viewed_conversation_does_not_count_mention`, `reconnect_refetch_keeps_older_pages_and_local_rows`, `message_changed_updates_row`, `message_deleted_removes_row`, `reaction_events_update_counts_and_mine`, `marked_event_clears_unread_from_another_client`, `joined_adds_conversation_left_removes_it`, `thread_reply_updates_open_thread_and_parent_count`, `reconnect_refetches_counts_and_open_history`, `connecting_banner_after_three_seconds_offline`, `auth_failure_signs_out`, `events_are_written_to_store`.
- Acceptance: tests green, paused tokio time for delays.

### T3d. Demo live events
- [x] Done

- Files: `crates/core/src/demo.rs`, `crates/core/tests/core.rs`, `scripts/gate` (sets `RUSTY_SLACK_DEMO_LIVE=0` on the line that starts the snap binary directly), `scripts/run` if it needs to pass the variable through.
- Interface: D23; demo events go through the same event handler as T3c. `Command::DemoTick` (`#[doc(hidden)]`).
- Tests: `demo_tick_delivers_events_through_realtime_path`, `demo_live_off_emits_nothing`, `demo_ticks_are_deterministic`.
- Acceptance: tests green; `scripts/run --demo --snap` output unchanged with live off.

### T3e. Incremental view rows
- [x] Done
Model: opus

- Message rows are kept per loaded message (`rows::Messages`) and shared as `Arc<MessageRow>`; a publish builds only rows whose message, previous message or divider changed (`incremental_rows_match_full_rebuild`). `Command::ScrolledAway` ends "at the latest" and drops a waiting mark (`scrolled_away_message_counts_mention_and_no_auto_mark`).
- Publish with the 10,000-message firehose open and one new message: release 9.5 ms to 0.03 ms, dev 53 ms to 0.17 ms (first build unchanged: 11 ms release, 56 ms dev).

### A1. Composer
- [x] Done

- Files: `crates/app/src/ui/{composer.rs (new), messages.rs, mod.rs, theme.rs, icons.rs}`, `crates/app/tests/composer.rs`, `crates/app/tests/scenes.rs` (D24 harness, first scenes).
- UI check: user goal: write and send a message without leaving the keyboard. States: empty (placeholder, Send disabled), typing (Send enabled, field grows, size change over `SHORT` to `MEDIUM` token per motion.md), long (12 lines then scrolls), sending (pending row dimmed), failed (row shows "Not sent", Retry, Remove). Shared components: `clickable`, theme tokens, Rune `text_input` + `auto_grow`; new `composer` component (no existing one).
- Tests: `enter_sends_and_clears_composer`, `shift_enter_inserts_newline`, `blank_composer_does_not_send`, `failed_send_shows_retry_and_remove`, `composer_focused_when_conversation_opens`.
- Acceptance: tests green; scene snaps for critique; demo send works.

### A2. Hover toolbar, inline edit, delete
- [x] Done

- Files: `crates/app/src/ui/{messages.rs, message_actions.rs (new), modal.rs (new), composer.rs}`, `crates/app/tests/editing.rs`, scenes.
- UI check: goal: fix or remove your own message. Up in an empty composer edits the last own message (`last_own_ts`). States: hover (toolbar appears at once, fades out over `SHORT`), editing (row swaps to field, fade-through), saving, empty save (delete confirm), confirm modal (scrim, appears at once). Own messages only for Edit and Delete.
- Tests: `up_in_empty_composer_edits_last_own_message`, `inline_edit_enter_saves_and_esc_cancels`, `empty_edit_asks_to_delete`, `delete_asks_to_confirm`, `edit_and_delete_only_on_own_messages`.
- Acceptance: tests green, critique pass.

### A3. Read state, divider, older history, connection banner
- [x] Done

- Files: `crates/app/src/ui/{messages.rs, mod.rs}`, `crates/app/tests/reading.rs`, scenes.
- UI check: goal: see what is new and catch up. Esc (not in a field with text, no menu open) sends `MarkRead`. At the bottom, `ViewedLatest`. Top within one screen sends `LoadOlder` once per page, position kept (D20). Divider from `new_divider`. Banner from `connecting_banner`, fades in and out. Simulated demo events visible live.
- Tests: `esc_marks_conversation_read`, `new_divider_shows_above_first_unread`, `scrolling_to_top_loads_older_and_keeps_position`, `reaching_bottom_reports_viewed_latest`, `connecting_banner_follows_state`.
- Acceptance: tests green, critique pass.

### A4. Thread pane
- [x] Done

- Files: `crates/app/src/ui/{thread.rs (new), mod.rs, messages.rs, composer.rs}`, `crates/app/tests/thread.rs`, scenes.
- UI check: goal: read and answer a thread beside the channel. Opens from "N replies" or Reply in thread; size change over `MEDIUM`; header "Thread" + channel label + close X; root message, replies, composer "Reply..." with the broadcast checkbox (label from `broadcast_label`); Up edits your last reply; resize by drag (layout follows the pointer, no animation); Cmd+. and X close it. States: loading (root shown, replies fade in), empty, long (scrolls).
- Tests: `reply_count_opens_thread_pane`, `reply_with_also_send_broadcasts`, `close_button_and_cmd_period_close_the_pane`, `thread_pane_resize_clamps`.
- Acceptance: tests green, critique pass.

### A5. Reactions and emoji picker
- [x] Done

- Files: `crates/app/src/ui/{reactions.rs (new), emoji_picker.rs (new), messages.rs, composer.rs}`, `crates/app/tests/reactions.rs`, scenes.
- UI check: goal: react to a message in one click. Pills under the body; click toggles; add pill and toolbar button open the picker; search filters through `search_emoji`; Enter picks the first; Esc closes; the composer's emoji button inserts `:name:`.
- Tests: `clicking_reaction_toggles_own`, `picker_filters_and_enter_picks_first`, `picker_esc_closes`, `composer_emoji_button_inserts_shortcode`.
- Acceptance: tests green, critique pass.

### Close
- [ ] Review A- or better (`my-review` over `main..feat/phase-1`)
- [ ] Landing: rebase on main, `scripts/gate full`, fast-forward main, push main, delete this plan file in the landing commit, remove worktrees and task branches.

## Review log

(rounds, grades, findings and how each closed)

- Round 1 (head 05426b0): 2 blockers, 5 majors, minors; full gate green (224 tests). Fix wave 1 part 1 (core): commit "Review round 1 fixes, part 1: core, store, api"; refetches keep messages that arrive meanwhile, late echoes match by posted ts, reaction revert undoes one toggle, `MessageRow.thread_ts`, `edit_changed`.
- Fix wave 1 part 2 (app): a broadcast row opens its parent thread, stale edit/menu/picker/confirm close when their message is deleted, one `clickable` core, one `submit(pane)` and one `pane_info` lookup, `edit_changed` used, thread list keyed by root, blank picker Enter does nothing, `RUSTY_SLACK_DEMO_LIVE` noted in CLAUDE.md, layout-pinning tests trimmed.
- Round 2: fix wave 1 verified (all round-1 findings fixed except the clickable dedupe); 2 new majors in fixed code (early echo text match, mark unread from another client). Fix wave 2: an early echo falls back to the oldest pending row when the text differs, an older `*_marked` with unread count above 0 moves the cursor back, one generic `clickable`, reaction revert test made deterministic.
- Fix wave 2 verify: clickable and mark-unread fixed; the echo fallback could drop a failed send. Casper away (D39): default taken, a fallback-matched echo never deletes a failed send (it shows Failed). Fix: the local row records whether its echo matched by text (links compared by what they show); only a text-matched echo drops a failed send, a fallback one leaves it Failed and the other message as sent.
- Echo verify: fallback-hidden sends now upgrade to a text match when their own echo arrives. A text match takes any unsent row not already text-matched, so a later failure drops it and the phone message stays sent.
