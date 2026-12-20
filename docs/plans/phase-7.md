# Phase 7: content features

Branch `phase-7`, worktree `/Users/casper.verswijvelt/rusty-slack-phase7` (its own `target/`). All tasks run one at a time in this worktree (disk: the main checkout's target is 31 GB, about 56 GB free; no second worktree). Lands on `main` by the contract: rebase on main, `scripts/gate full`, fast-forward main, push main. Casper is away: every choice takes a default, logged under "## Phase 7 defaults" in `docs/review-later.md` (choice, alternative, cost of changing later) in the commit of the task that takes it.

Each task: tests first, one commit on `phase-7` (the plan tick goes in it). The pre-commit hook runs `scripts/gate fast`. While iterating run only the touched test files; heavy runs go through `~/dotfiles/claude/tools/heavy-slot` (exit 75: rerun the same command). Run `df -h /Users` before each wave; stop under 20 GB free. Disk note (orchestrator): after T2 free space fell from 55 to 31 GB (worktree target/debug 24 GB, mostly stale workspace test binaries in deps). When free space is under 28 GB before a task, first run `cargo clean -p rusty-slack -p slack-core -p slack-api -p slack-store -p slack-auth` in the worktree (keeps dependency builds) and delete `target/debug/incremental`.

Hard rules for every task:
- Never write to Casper's workspace: no real upload, status, pin, bookmark, share, schedule or reminder call. No Keychain probe. Tests use the mock HTTP server with recorded fixtures or the fake source; demo mode serves every new call locally.
- Secrets (token, `d` cookie) never in logs, errors, panics, fixtures, SQLite or files. The upload POST to `upload_url` sends no token in the URL or logs.
- Headless only (`scripts/run --demo --snap`); no real notifications.
- No logic in `crates/app`: data decisions live in `slack-core` with tests. Only `crates/app` uses Rune.
- Motion per `docs/motion.md` (popovers and menus appear at once, fade out over SHORT; panels and strips change size over MEDIUM; swaps through `ui/switcher.rs`). A control without a working action renders disabled.
- Demo shows every phase 7 feature. New demo content must not change the first view `scripts/check-snap` measures unless the task updates the check with measured values.
- Scroll bench stays green (p95 within its budget). CI green on macOS, Windows, Linux.
- File size rule: no file over the limit in `crates/app/tests/file_size.rs` and `crates/core/tests/file_size.rs`; split rather than grow a file past it.

## Scope

In: file upload (Cmd+O, drag and drop, paste, preview strip, progress, threads too); link previews (unfurl attachments, bot attachments, Block Kit section, header, context, divider, image; hide an unfurl on your own message); profiles (popover from name or avatar) and status (Cmd+Shift+Y, clear-after, status emoji next to names); pins (P, pinned list in the header) and bookmarks (bar: read, open, add a link); message actions (Forward F, Copy link, quick reactions in the hover toolbar); scheduled messages (send-button menu, scheduled list) and Remind me (M).
Out: interactive Block Kit (buttons, selects, inputs: shown disabled or skipped), editing or deleting bookmarks, editing a scheduled message (delete and reschedule only if cheap), snippets and posts, huddles, open issues #8, #12, #26, #29, #31, #37, #39 (need Casper's session or unrelated). Small fixes in touched code are in scope; anything else becomes an issue.

References: `docs/reference/slack-web-api.md` "## Phase 7: content features" (shapes, sources) and `docs/reference/slack-ui.md` "## Phase 7 reference (derived)" (sizes). Both landed in 6216df9.

## Tasks

- [x] T0 API and UI reference (6216df9)
- [x] P1 pure-move splits (no behaviour change)
- [x] T1 slack-api: upload transport and files methods. Model: opus
- [x] T2 slack-api: types and methods for unfurls, profiles, pins, bookmarks, share, schedule
- [x] T3a core: rich content in store and rows, image proxy, demo #links
- [x] T3b core: hide unfurl, unfurls arriving in message_changed
- [x] T4 app: draw rich content and hide unfurl
- [x] T5 core: upload pipeline and pending files per composer. Model: opus
- [x] T6 app: Cmd+O, drag and drop, paste, preview strip, progress
- [x] T7a core: status math, set and clear status, status emoji, expiry
- [x] T7b core: profile view data, user change merge, demo statuses
- [x] T8 app: profile popover, set status (Cmd+Shift+Y), status emoji next to names
- [x] T9 core: pins and bookmarks
- [x] T10 app: P, pinned list, bookmarks bar, add a link
- [x] T11 core: forward, copy link, quick reactions
- [x] T12 app: forward modal (F), copy link, full hover toolbar
- [x] T13 core: scheduled messages, Remind me custom time
- [x] T14a app: send-button menu and the date and time modal (schedule and Remind me Custom)
- [x] T14b app: Scheduled view, sidebar row, composer note

After each app task (T4, T6, T8, T10, T12, T14): a fresh critique agent compares demo snaps of the new UI (light and dark) with `reference-shots/` and `docs/reference/slack-ui.md`; its majors become a fix wave by a fresh implementer before the next task. Then `my-review` over the branch, fix waves, landing, plan close.

Snaps of a non-default view: the implementer of each app task adds what it needs to reach the new UI headless (preferred: an existing scene test that writes a PNG, or a demo env var that opens a channel or popover for `--snap`), documents the command in its report, and puts the PNGs in the scratchpad `shots/` folder.

## Defaults (each goes to docs/review-later.md "## Phase 7 defaults" in the commit of the task that takes it; T1 creates the heading after "## Phase 6 defaults", quoting Casper's words as Phase 6 does)

- D1 Upload uses the documented `files.getUploadURLExternal`, POST, `files.completeUploadExternal` (one complete call per message, text as `initial_comment`) · alt: the web client's `files.getUploadURL`, `files.completeUpload`, `files.share` · cost: a second flow in slack-api and core; needed for rich_text with files or broadcast.
- D2 The upload POST sends raw bytes (`application/octet-stream`) to the returned `upload_url` on `files.slack.com` only, no token, no cookie; progress counts bytes written · alt: multipart, or the cookie · cost: one function.
- D3 A reply with files cannot also go to the channel: the "Also send to" box is ignored for a send with files (documented complete has no broadcast) · alt: the web flow (D1) · cost: see D1.
- D4 Upload limits: up to 10 files per message, 1 GB each (Slack's limit), read from disk in chunks; a pasted image becomes `Pasted image <date>.png` · alt: other names · cost: constants.
- D5 Unfurl and bot images load through `https://slack-imgs.com/?c=1&o1=ro&url=<encoded>` with no cookie (host added to the media allowlist without cookie); an `image_url` already on an allowlisted host loads as today · alt: load the original host directly (leaks the user's IP to any site) · cost: one function.
- D6 Hide an unfurl on your own message uses web-only `chat.deleteAttachment` (channel, ts, attachment id), after checking the attachment's `from_url` still matches; no retry · alt: not offered · cost: one call.
- D7 Block Kit: section (text, fields, image accessory), header, context, divider, image are drawn; actions, inputs and other interactive blocks are skipped, and a message with nothing drawable shows its `text` or `fallback` · alt: draw buttons disabled · cost: one row kind per block.
- D8 Status set and clear use `users.profile.set` with a session token (documented for user tokens; works with xoxc per wee-slack) · alt: none · cost: none.
- D9 Status presets are Slack's defaults (In a meeting 1 hour, Commuting 30 minutes, Out sick Today, Vacationing Don't clear, Working remotely Today); clear-after options Don't clear, 30 minutes, 1 hour, 4 hours, Today, This week; workspace presets (`team.prefs.get`) are not read; no scheduled statuses · alt: workspace presets and the custom range · cost: one web-only call; a date range picker.
- D10 A status shows only while `status_expiration` is 0 or in the future; core expires it locally at that time · alt: wait for `user_change` · cost: none.
- D11 Status emoji next to names: message headers and the sidebar DM rows, 16 px, 8 px left gap (sidebar 4); the profile popover shows it at 20 px with the text · alt: also in thread headers and the switcher · cost: small.
- D12 Profile popover: avatar, name, title, local time (from the user's `tz`, "10:42 local time"), status, Message button (opens or starts the DM); no phone, email or custom fields · alt: the full profile panel · cost: a panel task.
- D13 Pins: P on a focused message and "Pin to channel" / "Unpin from channel" in More; a pinned message shows Slack's "Pinned by <name>" line above it with a light yellow row tint; the pinned list is a popover from a pin button in the channel header with the count, newest first, a click jumps to the message · alt: Slack 2026's Pins tab · cost: a tab strip in the header.
- D14 Bookmarks bar under the channel header, 44 tall, only when the channel has bookmarks or the Add button is used; link bookmarks open in the browser; others (files, folders, workflows) show by title and open their link if any; "Add a bookmark" adds a link (URL plus optional name); no edit, remove or reorder · alt: Slack 2026's tabs, edit and remove · cost: a menu per chip.
- D15 Bookmark calls send both `channel` and `channel_id` (and `bookmark` and `bookmark_id`) as sources disagree · alt: one name each after a probe · cost: none.
- D16 Forward uses web-only `chat.shareMessage` (channel, timestamp, share_channel, text); on `unknown_method` or `not_allowed`-class errors it falls back to `chat.postMessage` with the note and the permalink · alt: always the permalink post · cost: one call.
- D17 Forward modal: one destination picked from the conversations the switcher knows (channels and DMs), an optional note, a preview card · alt: several destinations, people without a DM · cost: a multi-select field.
- D18 Copy link builds `https://<ws>.slack.com/archives/<C>/p<ts digits>` (replies add `?thread_ts=<root>&cid=<C>`) locally, no call, and toasts "Link copied" · alt: `chat.getPermalink` · cost: one call.
- D19 Quick reactions: the first three of the `frecency` pref, else `emoji_use` (`users.prefs.get`, web-only, read once per sync), padded with Slack's defaults `slightly_smiling_face`, `heart`, `+1`; the client never writes the pref · alt: a local count of what you used here · cost: one call.
- D20 Hover toolbar order as Slack: three quick reactions, Add reaction, Reply in thread (channel pane), Forward, Save for later, More; More adds Copy link, Pin or Unpin; F forwards a focused message · alt: none · cost: none.
- D21 Scheduled messages use the documented `chat.scheduleMessage`, `chat.scheduledMessages.list`, `chat.deleteScheduledMessage`: shapes are documented, but a session token is unprobed and the list shows only messages this client scheduled, not ones from the web client · alt: the web client's `drafts.*` with `date_scheduled` (shows every scheduled message; shapes inferred, uncaptured) · cost: a second implementation in slack-api and core.
- D22 Send-button menu rows follow Slack's weekday rules (Later today at 9:00 AM before 8:00 Tue to Fri, Later today at 1:00 PM from 8:00 to noon, Tomorrow at 9:00 AM Tue to Thu afternoons, Monday at 9:00 AM, Next Monday on Mondays, Custom time); custom time is a date and quarter-hour time, 5 minutes to 120 days ahead, in the user's zone; text only (no files) · alt: always Tomorrow and Monday · cost: one function.
- D23 Scheduled list: a "Scheduled" view in the sidebar's top rows (beside Threads, Later; shown only while something is scheduled) shows every scheduled message with its time, newest due first, with Send now, Reschedule and Delete; the channel shows "N scheduled messages" with a See all link above the composer · alt: Slack's "Drafts and sent" view · cost: a view with tabs.
- D24 Remind me stays on `saved.add` / `saved.update` with `date_due` (what the web client does today; `reminders.add` was retired for Later in 2023 and cannot attach a message) · alt: `reminders.add` as Casper wrote · cost: one more method; the reminder would not show in Later.
- D25 Remind me rows In 20 minutes, In 1 hour, In 3 hours, Tomorrow (9:00), Next week (Monday 9:00), Custom (the same date and time dialog as D22) · alt: Slack's live list (unconfirmed) · cost: one function.
- D26 One decisions.md line records the new web-only methods (`chat.shareMessage`, `chat.deleteAttachment`, `users.prefs.get`) and the session use of `users.profile.set`, as phase 5 did · alt: none · cost: none.

Decide yourself (no log): exact icons, tooltip copy that Slack's reference does not fix, file splits, test helper names, private function names.

## T1 slack-api: upload transport and files methods. Model: opus

Files: `crates/slack-api/src/client.rs` (or a new `methods/files.rs`), `Cargo.toml` (reqwest `stream` feature if needed), `crates/slack-api/tests/` (new `upload.rs`), `crates/core/src/source.rs` (trait defaults only).
Interfaces:
- `Client::get_upload_url(&self, filename: &str, length: u64) -> Result<UploadSlot>`; `UploadSlot { upload_url: String, file_id: String }`.
- `Client::upload_bytes(&self, slot: &UploadSlot, reader: impl AsyncRead + Send + 'static (or a chunk stream), length: u64, progress: impl Fn(u64) + Send + Sync + 'static) -> Result<()>`: POST raw body to `upload_url`; the URL must be https on `files.slack.com` (loopback http allowed in tests through the same rule `Client::new` uses), else `Error::Unsupported`; no token, no cookie; non-200 is an error whose text never includes the URL's query.
- `Client::complete_upload(&self, files: &[(String /*id*/, String /*title*/)], channel: &str, thread_ts: Option<&str>, initial_comment: Option<&str>) -> Result<CompletedUpload>`; `CompletedUpload { files: Vec<File> }` (lenient), plus the message ts from `shares.*.<channel>[0].ts` when present.
- `SlackSource` trait: matching defaulted methods returning `Err(Unsupported)`; `impl for Client` and `SessionClient` forward.
Tests (`crates/slack-api/tests/upload.rs`, local mock server):
- `get_upload_url_sends_filename_and_length`
- `upload_posts_raw_bytes_without_token_or_cookie`: mock asserts no `token` field, no `Cookie` header, body bytes equal.
- `upload_reports_progress_up_to_length`: progress values are increasing and end at length.
- `upload_refuses_a_non_slack_host`
- `upload_error_does_not_leak_url_query`
- `complete_upload_sends_files_json_channel_thread_and_comment`
- `complete_upload_reads_message_ts_from_shares`
Acceptance: tests green, `cargo test -p slack-api` green, fast gate green. Commit creates "## Phase 7 defaults" with D1 to D4.

## T2 slack-api: types and methods

Files: `crates/slack-api/src/types.rs` (759 lines: put new types in `types/` modules: `types/attachments.rs`, `types/blocks.rs`, `types/profile.rs`, `types/pins.rs`), `methods/` (new `methods/content.rs` or split by area), `crates/core/src/source.rs` (trait defaults; source.rs is at 766 lines, so move the new defaults into a new `source/` submodule or split first), gateway event parsing (`crates/slack-api/src/gateway*`).
Types (all fields optional, lenient, one bad attachment or block never drops the message):
- `Message` gains `attachments: Vec<Attachment>`, `blocks: Vec<Block>`, `pinned_to: Vec<String>`. `Attachment` per the reference (id, fallback, pretext, title, title_link, text, footer, footer_icon, ts, color, from_url, original_url, service_name, service_icon, is_app_unfurl, author_name, author_icon, author_link, author_id, author_subname, image_url, image_width, image_height, thumb_url, fields, is_share, is_msg_unfurl, is_reply_unfurl, channel_id, channel_name, message_blocks (first message's blocks), files, blocks). `Block` an enum: `Section{text, fields, accessory_image}`, `Header{text}`, `Context{elements}`, `Divider`, `Image{url, alt, title, w, h}`, `RichText(raw)` (keep whatever is already done for rich_text), `Other`.
- `User` gains `title, tz, tz_offset, status_text, status_emoji, status_expiration, image_192` (from `users.info`; `RawProfile`).
Methods (thin, one test each):
- `users_profile_set_status(text, emoji, expiration)` (`users.profile.set`, `profile` JSON), `users_prefs_get(names) -> serde_json::Map` (lenient).
- `pins_add(channel, ts)` (`already_pinned` is ok), `pins_remove(channel, ts)` (`no_pin` ok), `pins_list(channel) -> Vec<PinnedItem{created, created_by, message}>`.
- `bookmarks_list(channel) -> Vec<Bookmark{id, title, link, emoji, icon_url, kind, rank}>` (sends `channel` and `channel_id`), `bookmarks_add(channel, title, link, emoji)`.
- `chat_share_message(channel, ts, share_channel, text) -> ts`, `chat_delete_attachment(channel, ts, attachment_id)`.
- `chat_schedule_message(channel, post_at, text, thread_ts) -> ScheduledMessage{id, channel, post_at, text}`, `chat_scheduled_list(cursor) -> (Vec<ScheduledMessage>, next_cursor)` (loop in core), `chat_delete_scheduled(channel, id)`.
- Gateway events parsed: `pin_added`, `pin_removed` (`channel_id`, `item.message.ts`), `bookmark_added`, `bookmark_updated`, `bookmark_removed` (channel id only is enough: core refetches), `user_change`, `user_profile_changed`, `user_status_changed` (a `User`), `message_changed` keeps the new attachments.
Tests (`crates/slack-api/tests/content.rs` and fixtures under the existing fixture folder; fixtures are recorded shapes from the reference with fake ids, never real data):
- `message_parses_unfurl_attachment_fields`, `message_parses_forward_card`, `bad_attachment_does_not_drop_message`, `message_parses_block_kit_sections`, `unknown_block_is_other`, `message_parses_pinned_to`
- `user_parses_status_and_tz`
- `profile_set_sends_status_json`, `prefs_get_reads_emoji_use`
- `pins_add_treats_already_pinned_as_ok`, `pins_list_parses_message_items`
- `bookmarks_list_sends_both_channel_names`, `bookmarks_add_sends_link`
- `share_message_sends_share_channel`, `delete_attachment_sends_id`
- `schedule_message_sends_post_at`, `scheduled_list_pages`, `delete_scheduled_sends_id`
- `gateway_parses_pin_bookmark_and_user_change_events`
Acceptance: all green; no file over 800 lines anywhere it applies; trait defaults exist for every new method so core compiles unchanged.

## T3 core: rich message content and hide unfurl

Files: `crates/store` (message record keeps attachments, blocks and pinned_to: a JSON column or the existing serialisation; bump the cache version, drafts untouched), `crates/core/src/view.rs` or `rows/` (665 lines: add `rows/content.rs`), `media.rs` (D5 proxy key), `sync` (Command `HideUnfurl{channel, ts, attachment_id}`), `realtime.rs` (message_changed keeps attachments and is not marked edited when only attachments changed), `demo/`.
View data on `MessageRow`: `attachments: Vec<AttachmentRow>`, `blocks: Vec<BlockRow>`, `pinned_by: Option<String>` (T9 fills it; add the field now as `None`).
- `AttachmentRow { id, kind: Unfurl | Bot | Forward, bar_color: Option<Rgb or hex>, service: Option<(icon MediaKey, name)>, author: Option<(icon, name)>, title: Option<(String, Option<url>)>, text: Vec<Span>, fields: Vec<(title, Vec<Span>)>, image: Option<ImagePreview>, thumb: Option<MediaKey>, footer: Option<String>, can_hide: bool, forward: Option<ForwardCard { author, avatar, channel_label, time_label, spans, from_thread: bool, link }> }`. Text through the existing mrkdwn parser; 700 chars or 5 lines then a "Show more" flag (no expand state in core beyond a bool the app toggles by command if cheap; else omit Show more and log a default).
- `BlockRow`: `Section { spans, fields, image }`, `Header(String)`, `Context(Vec<ContextItem>)`, `Divider`, `Image { preview, title }`.
- `can_hide`: own message, attachment has `from_url` (an unfurl).
- Hide: optimistic removal, `chat_delete_attachment`, revert and toast "Couldn't remove the preview" on error.
Demo (DemoSource keeps the change in memory): a new channel `#links` with: a website unfurl with image, a YouTube-style unfurl with thumb, a GitHub-style unfurl with fields, a bot message with a coloured attachment and fields, a Block Kit bot message (header, section with fields and image accessory, context, divider), a forwarded message card, and one of your own messages with an unfurl you can hide. Demo media keys (`demo:`) for every image. #firehose's first view unchanged.
Tests (`crates/core/tests/content.rs`, `rows` unit tests):
- `unfurl_attachment_becomes_row`, `bot_attachment_keeps_colour_and_fields`, `forward_card_uses_message_blocks`, `block_kit_section_header_context_divider_image`, `actions_block_is_skipped`, `message_with_only_actions_shows_fallback_text`
- `unfurl_image_goes_through_proxy`, `allowlisted_image_is_not_proxied`
- `hide_unfurl_removes_optimistically_and_reverts_on_error`, `hide_unfurl_only_offered_on_own_unfurl`
- `unfurl_in_message_changed_does_not_mark_edited`
- `attachments_survive_cache_round_trip`
Acceptance: green; snap check unchanged (#firehose untouched); scroll bench row build not slower (rows cache by RowKey still).

## T4 app: draw rich content and hide unfurl

Files: new `crates/app/src/ui/attachments.rs` (and `blocks.rs` if large), `ui/messages.rs` (713 lines: one call site only), `ui/message_actions.rs` (hover X on a hideable unfurl).
Look: `slack-ui.md` Phase 7 "Unfurl attachment" (card max 600, 4 px bar radius 8, body padding 0 12, 15 px, image inside 360 x 360, thumb 80 right). Title opens `title_link` with `tx.open_url`. Forward card: avatar 20, author bold, text, footer "Posted in #channel | <date>" with "View message" link (jumps when the channel is known, else opens the link). Section fields in two columns. Header 18 bold. Context 13 `content-sec` with 16 px images. Divider 1 px `otl-ter`.
Hide: an X button at the card's top right on hover for `can_hide`, tooltip "Remove preview", sends `Command::HideUnfurl`.
Tests (`crates/app/tests/content.rs`, headless): `link_unfurl_card_draws_title_and_image`, `hide_button_only_on_own_unfurl`, `forward_card_view_message_jumps`. Scroll bench `design_bench` and `scroll_bench` in release within budget (report numbers).
Shots: `#links` light and dark into scratchpad `shots/t4-*.png`. Acceptance: tests green, snap gate green, bench numbers reported.

## T5 core: upload pipeline. Model: opus

Files: new `crates/core/src/uploads.rs` and `sync/uploads.rs`, `sync/mod.rs` (commands), `sync/writes.rs` (send with files), `demo/` (fake upload with progress over about 1.5 s per file in live demo; instant in snaps and tests).
Model: per composer key (`drafts::composer_key(channel, root_ts)`) a list of `PendingFile { local_id, name, size, kind_label, preview: Option<MediaKey> (local image thumbnail key for images), state: Queued | Uploading{sent, total} | Uploaded{file_id} | Failed(String) }`. Uploads start at attach time (as Slack does), so Send waits only for the rest.
Commands: `AttachFiles { key, paths: Vec<PathBuf> }`, `AttachBytes { key, name, bytes: Vec<u8>, mime }` (paste), `RemovePending { key, local_id }` (cancels an upload in flight), `RetryPending { key, local_id }`. `Send` with pending files: waits for every upload, then one `complete_upload` with all ids, text as `initial_comment`, `thread_ts` for replies (D3), then clears the list; text only sends stay on `chat.postMessage`. A failed upload blocks Send with a toast "Couldn't upload <name>"; removing it unblocks. Files never leave memory or the chosen path (no copy into the cache folder, except the pasted bytes held in memory until sent).
Local image previews: a `MediaKey` like `local:<local_id>` that core serves from the file or the bytes (downscaled by the existing decoder), never from the network.
Limits D4: over 10 files or over 1 GB per file: refuse with a toast, nothing added.
View data: `ViewState.pending_files: Arc<HashMap<String /*key*/, Vec<PendingFileRow{ local_id, name, size_label, kind_label, preview, progress: Option<f32>, failed: Option<String> }>>>`, `can_send` true with files and no text.
Tests (`crates/core/tests/uploads.rs`, fake source with a gate on `upload_bytes`):
- `attach_starts_upload_and_reports_progress`
- `send_waits_for_uploads_then_completes_once_with_all_ids_and_text`
- `send_in_thread_passes_thread_ts`
- `remove_pending_cancels_upload_and_drops_file`
- `failed_upload_blocks_send_until_removed_or_retried`
- `pasted_bytes_upload_with_pasted_name`
- `too_many_or_too_big_files_are_refused`
- `pending_files_are_per_composer_key`
- `local_preview_key_never_hits_network`
- `demo_upload_posts_message_with_files`
Acceptance: green; no secret in any error; demo upload works in live demo.

## T6 app: upload UI

Files: `ui/composer.rs` (458 lines; new `ui/pending_files.rs` for the strip), `ui/keys.rs` (Cmd+O, Ctrl+O on Windows and Linux), message pane and thread pane drop targets.
- Cmd+O and the "+" button's "Upload from your computer" item open `Tx::open_files` and send `AttachFiles` to the focused composer (thread composer when the thread pane has focus, else the channel's).
- Drag and drop: `on_drop_files` on the message pane and the thread pane; while hovering (`on_drop_hover`), an overlay "Upload to #channel" (or "Upload to thread") fades in over SHORT.
- Paste: `on_input_paste` on the composer: files or an image on the clipboard become `AttachFiles` / `AttachBytes`; text pastes go through as today.
- Strip above the text in the composer: 72 x 72 tiles (image thumb cover fit, else a file icon tile with name and kind), 8 gap, remove button 20 at top right on hover, 3 px progress bar under a tile while uploading, failed tile outlined `danger` with Retry. The strip appears and disappears as a size change over MEDIUM.
- Send enabled with files and no text.
Tests (`crates/app/tests/uploads.rs`): `cmd_o_attaches_to_focused_composer` (dialog stubbed: if Rune's headless runtime cannot answer a dialog, test through the command path and log it), `dropped_files_attach_to_the_pane_under_the_pointer`, `pasted_image_attaches`, `strip_remove_button_sends_remove`, `send_enabled_with_only_files`.
Shots: composer with an image and a PDF pending, one uploading, light and dark. Acceptance: tests green, snap gate green.

## T7 core: profiles, status, status emoji

Files: `crates/store` (user record gains title, tz, status text, emoji, expiration, image_192; bump cache version), `core/src/sync/users.rs`, new `core/src/status.rs` (presets and clear-after math), `core/src/profile.rs` (popover view data), `realtime.rs` (user_change family), `view_sidebar.rs` (DM row status emoji), rows (author status emoji), `demo/`.
- `status::presets() -> [Preset{emoji, text, clear: ClearAfter}]` (D9), `ClearAfter::{Never, Minutes30, Hour1, Hours4, Today, ThisWeek}`, `fn expiration(clear: ClearAfter, now: DateTime<Tz>) -> i64` (Today: 23:59:59 local; This week: Friday 23:59:59 local, or today when it is already Friday to Sunday? use Slack: the coming Friday, and on Saturday and Sunday the Sunday 23:59:59; log it).
- `Command::SetStatus{text, emoji, clear}`, `ClearStatus`: optimistic self user update, `users_profile_set_status`, revert and toast on error.
- `Command::OpenProfile{user_id}`: fetch `users.info` when the cached record lacks the new fields or is older than 10 minutes; view data `ProfileView{ user_id, name, display_name, title, avatar (192), local_time_label ("10:42 AM local time" in that user's zone, 12 or 24 hours as the message clock does), status: Option<(EmojiRef, text, until_label)>, presence, is_self, dm: Option<channel id> }` on `ViewState.profile`.
- `Command::MessageUser{user_id}`: opens the existing DM or `conversations.open` (exists from phase 5 New message) and selects it.
- Status emoji next to names: `MessageRow.author_status: Option<EmojiRef>`, sidebar DM rows `status: Option<EmojiRef>`; expired statuses never show (D10); core re-publishes at the next expiration.
- Self status in view data for the workspace menu ("Set a status" or the current status with Clear).
Demo: three demo users with statuses (one expiring in the live demo), titles and zones; setting your own status works in memory.
Tests (`crates/core/tests/status.rs`, `profile.rs`):
- `clear_after_today_ends_at_local_midnight`, `clear_after_this_week_ends_friday_night`, `presets_match_slack_defaults`
- `set_status_is_optimistic_and_reverts_on_error`, `clear_status_sends_empty_fields`
- `expired_status_is_hidden_and_republished_at_expiry`
- `user_change_updates_status_in_rows_and_sidebar`
- `profile_local_time_uses_user_zone`, `profile_fetches_missing_fields_once`
- `message_user_opens_existing_dm_or_creates_one`
Acceptance: green; snap unchanged (no status on #firehose authors above the fold unless check-snap still passes: verify).

## T8 app: profile popover, set status, status emoji

Files: new `ui/profile.rs`, new `ui/status_modal.rs`, `ui/messages.rs` (name and avatar click; status emoji after the name), `ui/sidebar.rs` (DM status emoji), `ui/workspace_menu.rs` (Set a status / Clear status), `ui/keys.rs` (Cmd+Shift+Y, Ctrl+Shift+Y).
- Popover anchored to the clicked name or avatar, 300 wide (slack-ui.md), appears at once, fades out over SHORT; Esc or outside click closes; Message button sends `MessageUser`; on yourself the button reads "Set a status" (opens the modal).
- Status modal 520 wide: emoji button (opens the existing picker in a status target) plus text field (max 100), "Clear after" select with D9 options, preset list when the field is empty (clicking fills field, emoji and clear-after), footer Clear status (when set), Cancel, Save. Enter saves.
Tests (`crates/app/tests/profile.rs`): `clicking_author_name_opens_profile`, `profile_message_button_opens_dm`, `cmd_shift_y_opens_status_modal`, `preset_click_fills_status_and_clear_after`, `save_sends_set_status`.
Shots: popover and status modal, light and dark. Acceptance: tests green, snap gate green.

## T9 core: pins and bookmarks

Files: new `core/src/pins.rs`, `core/src/bookmarks.rs`, `sync/` handlers, `realtime.rs` (pin and bookmark events), store (pinned_to from T3; bookmarks cache optional: in memory per channel is enough), `demo/`.
- `Command::TogglePin{channel, ts}`: optimistic `pinned_to`/`pinned_by` update on the row and the list, `pins_add` / `pins_remove`, revert and toast on error; toast "Pinned to #channel" / "Unpinned".
- `Command::LoadPins{channel}` when the popover opens: `ViewState.pins: Option<PinsView{channel, rows: Vec<Arc<MessageRow>>, status: Loading | Ready | Failed}>`; header data `pin_count` from the last list or events (`has_pins`).
- `MessageRow.pinned_by`: "Pinned by you" or by name when `pinned_to` contains the channel (who pinned from the pins list or event when known, else "Pinned").
- Bookmarks: loaded with the channel's open (once per channel per session, refreshed on bookmark events); `ViewState.bookmarks: Arc<Vec<BookmarkRow{id, title, link: Option<String>, icon: Option<EmojiRef or MediaKey>}>>` in rank order. `Command::AddBookmark{channel, link, title}` (title defaults to the link's host), validated http or https URL, optimistic, error toast.
Demo: #general has 2 pins and 3 bookmarks; pin and bookmark changes in memory.
Tests (`crates/core/tests/pins.rs`, `bookmarks.rs`): `toggle_pin_is_optimistic_and_reverts`, `pin_event_from_other_client_updates_row_and_count`, `pins_list_newest_first`, `pinned_row_label`, `bookmarks_load_once_per_channel_and_refresh_on_event`, `add_bookmark_rejects_non_http_links`, `add_bookmark_is_optimistic_and_reverts`.

## T10 app: pins and bookmarks UI

Files: `ui/messages.rs` header (pin button with count beside the title), new `ui/pins.rs` (popover 400 wide, max 480, rows with sender, time, one-line text; click jumps with the existing jump), new `ui/bookmarks.rs` (bar 44 tall, chips 28, "Add a bookmark" opens a form modal with Link and Name; the existing `form_modal` has one field, so extend it with an optional second field or add a small two-field form), `keys.rs` (P), `message_actions.rs` (More: Pin to channel / Unpin from channel), pinned label row above a pinned message with the tint.
Tests (`crates/app/tests/pins.rs`): `p_toggles_pin_on_focused_message`, `header_pin_button_opens_list_and_row_jumps`, `bookmark_chip_opens_link`, `add_bookmark_form_sends_command`.
Shots: header with pins and bookmarks bar, pins popover, pinned message row, light and dark.

## T11 core: forward, copy link, quick reactions

Files: `sync/` (new `share.rs`), `core/src/permalink.rs`, quick reactions in `sync/users.rs` or a new `prefs.rs`, `demo/`.
- `fn permalink(team_url: &str, channel: &str, ts: &str, thread_root: Option<&str>) -> String` (D18). `Command::CopyLink{channel, ts}` returns the text to the app through a view-data one-shot or a command result the app copies with `Tx::copy` (pick what fits the existing toast/command pattern; the app must not build the link).
- `Command::Forward{channel, ts, to, note}`: `chat_share_message`, fallback D16, toast "Message forwarded" with a jump to the destination; destination list for the modal reuses the switcher matcher (`ForwardTargets` view data, query in, rows out).
- Quick reactions: `ViewState.quick_reactions: [EmojiRef; 3]` from `users_prefs_get(["emoji_use"])` (top three by count), else defaults D19; demo returns its own list.
Tests (`crates/core/tests/share.rs`): `permalink_for_message_and_reply`, `forward_sends_share_message`, `forward_falls_back_to_permalink_post`, `forward_targets_match_switcher_order`, `quick_reactions_from_emoji_use_top_three`, `quick_reactions_default_without_pref`.

## T12 app: forward, copy link, full toolbar

Files: new `ui/forward.rs` (modal 520: destination field with dropdown of matches, note field, preview card reusing the T4 forward card, Cancel and Forward), `message_actions.rs` (toolbar per D20; quick reaction buttons toggle the reaction through the existing reaction command), More menu Copy link, `keys.rs` (F).
Tests (`crates/app/tests/forward.rs`): `f_opens_forward_for_focused_message`, `forward_modal_sends_forward`, `quick_reaction_button_adds_reaction`, `copy_link_puts_link_on_clipboard` (assert the command or the clipboard request, whatever the headless runtime exposes).
Shots: hover toolbar, forward modal, light and dark. Check the toolbar against `slack-ui.md` "Message hover toolbar" (button 32, group padding 4, radius 12).

## T13 core: scheduled messages and Remind me custom

Files: new `core/src/schedule.rs` (menu rows D22, custom limits), `sync/scheduled.rs`, `views.rs` / view kinds (a `Scheduled` view kind; views.rs is at 763 lines: add the view in its own module), `saved.rs` (remind rows D25), `demo/`.
- `fn schedule_options(now: DateTime<Tz>) -> Vec<ScheduleOption{label, post_at}>` per D22; `fn remind_options(now) ` per D25 (extend the existing `remind_options_now`).
- `fn validate_custom(post_at, now) -> Result<(), &'static str>` (5 minutes to 120 days).
- `Command::Schedule{channel, thread_ts, text, post_at}`: clears the composer only after success (draft kept until then), toast "Message scheduled for <label>" with "See all".
- `Command::LoadScheduled`, `DeleteScheduled{channel, id}`, `SendScheduledNow{channel, id}` (delete then post; if the post fails the text goes into the composer draft so nothing is lost), `Reschedule{channel, id, post_at}` (schedule new then delete old; never delete first).
- View data: `ScheduledView{rows: Vec<ScheduledRow{id, channel, channel_label, text spans, when_label}>, status}`, `ViewState.scheduled_count_by_channel`.
- `Command::SetDue` with a custom time reuses the existing path.
Demo: two scheduled messages; all writes in memory.
Tests (`crates/core/tests/scheduled.rs`): `options_on_tuesday_morning`, `options_on_friday_afternoon`, `options_on_monday`, `custom_time_limits`, `schedule_keeps_draft_until_success`, `reschedule_schedules_before_deleting`, `send_now_restores_text_on_failure`, `scheduled_list_pages_and_counts_per_channel`, `remind_options_rows`.

## T14 app: schedule UI and Remind me custom

Files: `ui/composer.rs` (send chevron opens the menu: header "Schedule message", rows with times, separator, Custom time), new `ui/schedule_modal.rs` (date field and quarter-hour time select, "Time zone: ..." line, Schedule disabled outside limits), the Scheduled view (new `ui/views/scheduled.rs`), sidebar top row "Scheduled" (only when the count is above 0, as Slack's "Drafts and sent" stays: decide by the D23 default: always shown), composer note "N scheduled messages · See all" above the composer, `saving.rs` Custom remind enabled through the same modal.
Tests (`crates/app/tests/schedule.rs`): `send_chevron_opens_schedule_menu`, `schedule_row_sends_schedule`, `custom_time_modal_disables_out_of_range`, `scheduled_view_lists_and_deletes`, `remind_custom_opens_modal`.
Shots: send menu, custom modal, scheduled view, composer note, light and dark.

## Close

- Review: `my-review` over `main..phase-7`; fix waves by fresh implementers.
- Landing (last implementer): README features (new bullets for the phase 7 features) and Coming list (remove what shipped), `docs/review-later.md` "## Phase 7 live check" (numbered steps on Casper's real account: upload, unfurls, profiles and status, pins and bookmarks, forward and copy link, scheduled and Remind me; every write in a test channel or a DM with himself), decisions.md D26 line, delete this plan, rebase on main, `scripts/gate full`, fast-forward main, push main, check CI on all three OSes with foreground `gh run view`.
- Cleanup: remove worktree `/Users/casper.verswijvelt/rusty-slack-phase7` (its target goes with it), delete branch `phase-7` locally and any remote CI branch, delete scratchpad shots. Never touch `/Users/casper.verswijvelt/rusty-slack/target`.

## Plan review answers (binding, override the task text above)

General:
- Every task runs both `file_size` tests (`cargo test -p rusty-slack --test file_size`, `cargo test -p slack-core --test file_size`) before committing: the fast gate does not catch an oversized file.
- New `Command` variants: `Command::Forward` already exists (history navigation, sync/mod.rs:243); the share command is `ForwardMessage`. Reuse `Command::OpenDm{users}` (sync/mod.rs:343) instead of a new `MessageUser`.
- `RowKey` (rows.rs:27) gains generations for pin and status changes (status expiry bumps it), so cached rows never show a stale "Pinned by" or status emoji. T3a adds attachments to the row's identity the same way.
- Toast action label: `Toast` gets an action label (today hard-coded "Undo", toast.rs:35-37); T11 adds it (used by "See all" and the forward jump).
- Selects and dates: no select or date widget exists. A select is a `Menu` anchored to a field; a date is a text field parsed in core (`schedule.rs` or `status.rs`), the time a quarter-hour menu.
- Demo statuses and new demo content must keep the first #firehose view (snap) and the bench rows unchanged: statuses go on demo users who do not author #firehose's first view and whose DM rows are below the fold, or the task re-measures and updates check-snap with a recorded reason. Every demo user writes in #firehose (demo/mod.rs:254,290): add new demo users for statuses if needed.
- Global keys (Cmd+O, Cmd+Shift+Y) go through `is_command` like the others (that already maps to Ctrl on Windows and Linux). Headless tests use the existing `drop_files` and `copy_write_count` test hooks.

P1 (pure moves, Sonnet): split `crates/core/src/source.rs` (766: trait defaults into a `source/` submodule), `crates/core/src/realtime.rs` (708: message content and user events into their own module), `crates/core/src/sync/mod.rs` (661: `Command` into `sync/command.rs`, ViewState into its own file if it helps), `crates/app/src/ui/messages.rs` (713: the channel header into `ui/channel_header.rs`). Test count unchanged, all green, one commit.

T1: the upload uses the media HTTP client (no cookie, no 30 s total timeout) or a new cookie-less client; Content-Length set to `length` explicitly; reqwest `stream` feature; errors through `without_url()`. Trait methods get defaults and `Client`/`SessionClient` forward.

T2: `attachments`, `blocks` are `Option<Vec<_>>` like `files` (a `message_replied` parent has none and must not wipe unfurls, realtime.rs:585-613). `rich_text` blocks are dropped at parse (nothing renders them; keeps the cache and bench flat). `user_change` already parses (events.rs:276): add `user_status_changed` and `user_profile_changed` only. Attachment type includes `pretext` and attachment-level `blocks` (v2 cards: GitHub, Jira).

T3a: the store gets its own serialisable record types (it does not depend on slack-api), one JSON column each for attachments and blocks, plus pinned_to; cache version bump. Every attachment and block image goes through the slack-imgs proxy (D5), including service, author and footer icons; the allowlist change is in `crates/slack-api/src/client.rs:37-40`. `AttachmentRow` gains `pretext` and `blocks: Vec<BlockRow>`; an attachment with only blocks draws them. Image boxes reserve their size from the reported dimensions, else a fixed 360 x 200 box (no layout shift on load).

T3b: hide unfurl and `message_changed` with attachments (no "edited"). `on_user_change` is not touched here.

T5: a failed complete call after good uploads puts the text back in the composer (view-data signal, like T13), keeps the files in the strip, toasts. While Send waits for uploads the strip shows "Sending", no local row. Progress publishes at most every 100 ms. The posted message can arrive with stub files: refetch the message on `file_shared` / `file_change` (or when a file has size 0 and no mimetype). Local previews: core has no decoder and caps media at 16 MB (media.rs:32): serve the file's bytes under 16 MB as the media bytes (the app decodes as for any image), else no preview (file icon tile). `can_send` stays computed in the app from text plus `pending_files` non-empty and none failed (view data gives the list; the "none failed and some exist" bool comes from core).

T6: "+" opens a one-item menu ("Upload from your computer"); "+" stays disabled in the New message pane. "Also send to" renders disabled while files are pending (D3).

T7a / T7b: "fresh" reuses `user_refresh`'s fresh-this-run rule, no 10-minute clock. `user.tz` is read with chrono-tz, falling back to `tz_offset`. `on_user_change` (realtime.rs:345) drops users without a name: merge status fields into the existing record instead (partial `user_status_changed` payloads). Clear-after This week: the coming Friday 23:59:59 local; on Saturday and Sunday that Sunday 23:59:59 (log under D9).

T9: `pins.list` loads with bookmarks when a channel is opened, once per channel per session, refreshed by events: it gives the header count and the "Pinned by" names.

T10: the channel header has an "Add a bookmark" button (+ icon) so the first bookmark can be added when the bar is hidden. The bar appears and disappears as a size change over MEDIUM.

T11: `permalink()` is a public core function; the app passes `workspace_url` and calls `tx.copy`; no command needed (it is a pure function, not app logic).

T13: the composer clears on schedule success through a view-data signal (the text lives in app State). Per-channel scheduled counts load at launch and after each schedule write. Remind me Custom uses the same date and time dialog with limits 1 minute to 1 year.

T14b: the sidebar "Scheduled" row shows only when the count is above 0 (D23 updated; keeps the first view unchanged).

## Critique findings (fixed in one wave before the review, unless a major: then fixed before the next task)

T4 critique (no blockers or majors):
- [x] c1 Card footers (unfurl footer, forward "Posted in") use `text_tertiary`; should be `content-sec` (#454447 light, #b9babd dark), attachments.rs:213, :301.
- [x] c2 Legacy attachment field titles are 13 px secondary; should be body size, bold, primary, like the Block Kit fields.
- [x] c3 Neutral card bar nearly invisible in dark (#212428 on #1a1d21): use a visible neutral (dark `otl-ter`-like, about #35373b), keep light #eaeaea. Log the default.
- [x] c4 Forward and attachment footer dates: Slack style "Nov 30th" (ordinal, no year in the current year, year otherwise) and "Posted in #channel | Nov 30th | View message" with the separator before View message. Date label is core.
- [x] c5 Demo: an uploaded image posts as a file card, not an image preview; the demo should keep the bytes as a `demo:` media key so the posted image previews (core demo only).

T6 critique round 2 (round 1 blocker and majors fixed in c981442):
- [x] c6 Progress bar overhangs the card's 8 px bottom-left corner: clip it to the tile radius (pending_files.rs:262-268).
- [x] c7 Failed "!" mark is red on the pink PDF badge: drop it (outline, "Failed" and Retry suffice) or give it a white ring.
- [x] c8 Picture tile radius 8, reference says 4 (pending_files.rs:27).
- [x] c9 Strip bottom padding 8, reference says 12 (pending_files.rs:191).

T8 critique round 2 (round 1 major and minors fixed in 84947db):
- [x] c10 Popover status text is bold (profile.rs:159); Slack uses regular weight.
- [x] c11 A low opener: the shifted popover covers the clicked name; place it beside the opener (right of the avatar or name column) when there is room, so the name stays visible.

T10 critique round 2 (bar divider, icons, avatars, formatting fixed in 43029e9):
- [x] c12 (major, fix before review) Pinned popover rows still have no divider between them (pins.rs:144 adds a 0.5 hairline that never draws; the title rule does). Use a 1 px rule like the bookmarks bar fix.

T12 critique (toolbar matches; forward modal):
- [x] c13 (major) Forward destinations draw a letter tile for channels; use # for public, lock for private, avatar only for people (forward.rs:376-386; `ForwardTarget.kind` unused).
- [x] c14 Destination placeholder "Add a channel, person, or group"; note placeholder "Add a message, if you'd like."
- [x] c15 Preview card: time beside the name, footer "Posted in #channel | <date>", visible neutral bar (same as c3).
- [x] c16 (unverified) Slack may show the preview inside the note box; check against a real capture before changing; else keep and log.

Pins and forward follow-up round (c12, c13 majors fixed in 0e09ae6):
- [x] c17 Forward target lock icon (0.7) reads smaller and fainter than the # text (0.8): same visual size and weight (forward.rs:386-395). Date format in footers is c4.

T14a critique:
- [x] c18 (major) Send chevron is a grey glyph outside the green send tile; make Slack's split button: one green block, thin lighter divider, white chevron (slack-ui.md:302).
- [x] c19 (major) Date field is a bare text box "2026-12-21"; show a select-style field with a readable date ("Monday, December 21", "Today", "Tomorrow" from core) and a calendar icon or chevron, editable by typing as today.
- [x] c20 Menu rows: one left-aligned label "Monday at 9:00" (Slack), not day left and time right (the doc row is derived).
- [x] c21 Confirm button "Schedule Message"; header close X on the custom time modal.
- c22 24-hour clock kept: the app follows its message clock (logged default); not a fix.

Scheduling round 2 (c18 to c21 fixed in fcbd296):
- [x] c23 (major) Scheduled view rows are bare text; make them message rows: avatar (DM) or channel tile on the left, "Scheduled for <when>" 13 secondary above, then channel label and text (views/scheduled.rs:48-74).
- [x] c24 No divider between scheduled rows (scheduled.rs:136 hairline does not draw; use the 1 px overlay used for pinned rows).
- [x] c25 Custom modal "Time zone" line: content-pry at 70% (about #616061 light), not text_secondary (schedule_modal.rs:329-332).
- [x] c26 Scheduled rows start at x 369 while the header starts at 361: one left edge for the pane content.
- [x] c27 (minor) Scheduled list label reads "Scheduled for Tomorrow": lowercase via the same `sentence()` the toast uses (core/src/scheduled.rs:147).
- [ ] c28 (minor) Scheduled row avatar top aligns with the "Scheduled for" line; Slack aligns it with the author name (views/scheduled.rs).
- [ ] c29 (minor, low confidence) Forward dropdown suggestion names 13 px bold; Slack uses 15 px (forward.rs).

Seen during T10: `media.rs` `avatar_requests_media_once` failed once under full-suite load (2 requests, expected 1); passed alone. Check in review; fix or file.

## Open questions

None for Casper before the build: every choice above is a default (he asked for defaults while away).

## Phase review round 1 (11013c2): D, 1 blocker, 5 majors

Gate full green (941 tests), bench p95 0.98 / 0.35 ms. Every finding goes to the fix wave (wave A core, then wave B app).
- [x] r1 (blocker, confirmed) status::now_secs lags wall clock after macOS sleep (status.rs:154); use one wall-clock now (saved::now_secs) with an injectable test clock; drop the duplicate now_secs.
- [x] r2 (major, confirmed) scheduled reply thread kept only in memory (core/scheduled.rs:60); persist id -> thread_ts in the store so Reschedule and Send now keep the thread after restart.
- [x] r3 (major) forward note skips encode_outgoing (sync/share.rs:80, 101).
- [ ] r4 (major) apply_restore overwrites composer text typed since send (app pending_files.rs:178); restore only when the composer is empty or still equals the sent text, else keep the user's text (and a toast).
- [ ] r5 (major) status modal opens with ClearAfter::Never, so editing a timed status makes it permanent (status_modal.rs:62).
- [x] r6 (major) footer_date duplicates search_state::stamp ordinal formatting; when_label parses stamp output (rows/content.rs:251, schedule.rs:223).
- [x] r7 minors core: pins refetch loop leaves Loading (sync/pins.rs:66); unfurl X with no attachment id does nothing (rows/content.rs:348); upload length from attach-time metadata (files.rs:174); Feb 29 not tried next year (schedule.rs:265); `local:` keys from message URLs (rows/content.rs:122); cookie to author-supplied Slack-host image URLs (rows/content.rs:126); dead MessageRow::plain_text; pin_item_label decides in app (pins.rs:47); review-later Phase 7 lines misplaced and missing alternative/cost; c27.
- [ ] r8 minors app: profile popover survives conversation switch (intake.rs:37); Cmd+O attaches to hidden composer under a pane view (pending_files.rs:60); paste with text and image drops the text (pending_files.rs:139); no Remove while sending or on failed file (pending_files.rs:290); disabled send chevron gives no reason (schedule_modal.rs:79); duplicate hover action and 1 px top rule helpers (scheduled.rs:170, later.rs:234, pins.rs:206); c28; c29.
- Follow-ups to file at landing: bookmarks bar overflow "More" menu; edit scheduled text and keyboard access to scheduled row actions; bookmarks event refetch debounce; http Slack-host images; forward_query not reset on close; focus_composer under a pane view; views.rs at 800 lines.
- Closed with reason: "Schedule message" copy is Slack's own wording (schedule_menu.go).
