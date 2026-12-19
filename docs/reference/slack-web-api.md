# Slack web API shapes used in phase 5

Collected 2026-12-19 from public sources only. No call was made against a real workspace. Undocumented methods are web-client only, so parsing is lenient: every field optional, unknown fields ignored. Transport for all: `POST https://<ws>.slack.com/api/<method>`, form body with `token`, plus the `d` cookie (the existing `Client::call`).

Sources:
- Documented: `https://docs.slack.dev/reference/methods/<method>` (conversations.list, conversations.mark, conversations.create, stars.*, todos.*).
- `ankarhem/slackless` `docs/research/api-channels.md`, `api-activity.md`, `api-reactions-saved.md` (research notes citing the code below).
- `gammons/slk` `internal/slack/sections.go`, `client.go`, `testdata/ws_*.json`, `docs/superpowers/notes/2026-05-12-subscriptions-thread-endpoint.md`.
- `tammersaleh/slack-cli` `docs/sections.md`, `cmd/section.go`.
- `wee-slack/wee-slack` `slack/slack_api.py`.

## Sidebar sections (undocumented)

`users.channelSections.list`
- Params: `cursor` (optional, top-level `cursor` of the previous page). Loop until empty or repeated.
- Response: `{ok, channel_sections[], last_updated, count, cursor}`.
- Section: `channel_section_id` ("L..."), `name`, `type`, `emoji` (bare name or ""), `next_channel_section_id` (null on the tail), `last_updated` (unix s), `is_redacted`, `channel_ids_page{channel_ids[], count, cursor}`.
- `type`: `standard` (custom), `channels`, `direct_messages`, `recent_apps`, `stars`, `slack_connect`, `salesforce_records`, `agents`, `user_group`. Unknown types are kept and treated like `standard`.
- Order: linked list through `next_channel_section_id`; the head is the section nobody points to.
- `channel_ids_page.channel_ids` holds active ids only. No method pages it further (unknown).
- Enterprise Grid member token: error `team_is_restricted`.

`users.channelSections.create`: `name` (required), `emoji` (required, "" allowed). Response `{ok, channel_section_id}`.

`users.channelSections.set` (rename): `channel_section_id`, `name`, `emoji`. Omitted keys are cleared, so always send both. Response `{ok}`. `update`, `edit`, `rename` are `unknown_method`.

`users.channelSections.delete`: `channel_section_id`. Response `{ok}`.

`users.channelSections.channels.bulkUpdate`: form fields `insert` and `remove`, each a JSON string `[{"channel_section_id":"L...","channel_ids":["C..."]}]`. A move sends both in one call (insert into a channel already in a section is ignored otherwise). Omit an empty field. Response `{ok}` even if nothing moved.

Collapse state and section reorder: no API found. Collapse is client-local in the sources: gammons/slk sections spec (docs/superpowers/specs/2026-05-02-slack-native-sections-design.md: "Collapse/expand is client-local, Slack does not broadcast it"), oscarbc96/parla docs/providers/slack/web-client/sections.md (recorded web client calls, no collapse field), 3kh0/slack-datamine build/rtm-events.txt (section events, none for collapse).

Gateway events:
- `channel_section_upserted`: `channel_section_id`, `name`, `emoji`, `channel_section_type`, `next_channel_section_id`, `last_update`, `is_redacted`.
- `channel_section_deleted`: `channel_section_id`, `last_update`.
- `channel_sections_channels_upserted`, `channel_sections_channels_removed`: `channel_section_id`, `channel_ids[]`, `last_update`.
- Note the REST and gateway names differ: `type` vs `channel_section_type`, `last_updated` vs `last_update`.

## Prefs (undocumented)

`users.prefs.get` (no args, or `prefs` csv), `users.prefs.set` (`name`, `value`).
- `channel_sort`: `default` (alphabetical), `recent`, `priority`, `recent_dms`.
- `sidebar_behavior`: `""`, `hide_inactive_channels`, `hide_read_channels`, `show_mentions_only`, `hide_read_channels_unless_starred`.

## Threads view (undocumented)

`subscriptions.thread.getView`: `limit`, `fetch_threads_state=true`, `priority_mode=all`, `current_ts` (paging: the `latest_reply` of the last thread on the previous page; echoing `max_ts` repeats page 1).
- Response: `{ok, total_unread_replies, new_threads_count, has_more, max_ts, threads[]}`.
- Thread: `root_msg` (message with `channel`, `ts`, `thread_ts`, `last_read`, `subscribed`, `latest_reply`, `reply_count`), `latest_replies[]`, `unread_replies[]`.

`subscriptions.thread.mark`: `channel`, `thread_ts`, `ts`, `read` (1 or 0). Response `{ok}`.

Gateway: `thread_marked`, `thread_subscribed` with `subscription{channel, thread_ts, active, last_read, date_create}`.

## Activity (undocumented)

`activity.feed`: `types` (csv, e.g. `at_user,at_user_group,at_channel,at_everyone,keyword,thread_v2,message_reaction`), `mode=chrono_v1`, `limit` (20 to 50), `cursor`, optional `unread_only`.
- Response: `{ok, items[], response_metadata.next_cursor}`.
- Item: `is_unread`, `feed_ts`, `key` (e.g. `thread_v2-C...-<ts>`), `item{type, ...}`.
  - Mentions (`at_*`, `keyword`): `item.message{ts, channel, author_user_id, thread_ts, is_broadcast}`.
  - `thread_v2`: `item.bundle_info.payload.thread_entry{channel_id, thread_ts, latest_ts, unread_msg_count}`.
  - `message_reaction`: `item.message{...}` plus `item.reaction{user, name}`.
- Bodies are not in the feed: hydrate with `messages.list` (`message_ids` JSON `[{"channel":"C..","timestamps":["ts"]}]`, `org_wide_aware=true`; response `messages_data{<channel>:{messages[]}}`; at most about 8 channels per call, else `too_many_channels`).

`activity.markRead`, `activity.markUnread`: `entries` JSON `[{"type","key","feed_ts"}]`, all three required. Response `{ok}`.

## Saved for later (undocumented)

`saved.list`: `filter=saved`, `limit` (50), `cursor`, `include_tombstones=true`.
- Response: `{ok, saved_items[], counts{uncompleted_count, total_count, ...}, response_metadata.next_cursor}`.
- Item: `item_id` (channel id), `item_type` ("message"), `ts`, `date_created`, `date_due` (0 none), `date_completed`, `is_archived`, `state`.

`saved.add`: `item_type=message`, `item_id`, `ts`, optional `date_due`. Response `{ok, item}`.
`saved.update`: `item_type`, `item_id`, `ts`, and `mark` (`completed`, `uncompleted`) or `date_due` (0 clears). Response `{ok, item}`.
`saved.delete`: `item_type`, `item_id`, `ts`. Response `{ok}`.
Gateway: `saved_added`, `saved_updated`, `saved_deleted` (fields not confirmed).

The documented `todos.*` (changelog 2026-12-07) needs a user token with `todos:*` scopes; not confirmed for a session token, so not used.

## Counts

`client.counts` (already used) also accepts `thread_counts_by_channel=true`; the response has `threads{has_unreads, mention_count}` and `channels[]`, `mpims[]`, `ims[]` with `id`, `last_read`, `latest`, `mention_count`, `has_unreads`.

Mark all read: no single web method confirmed. Clients loop `conversations.mark` over the unread conversations.

## Documented

- `conversations.list`: `types` (csv `public_channel,private_channel,mpim,im`), `exclude_archived`, `limit` (max 999, 200 advised), `cursor`. Response `{channels[], response_metadata.next_cursor}`; channel has `id`, `name`, `is_private`, `is_archived`, `is_member`, `num_members`, `topic{value}`, `purpose{value}`, `created`.
- `conversations.join`: `channel`. Response `{channel}`.
- `conversations.leave`: `channel`. Response `{ok}`; `not_in_channel` is not an error to show; `cant_leave_general`.
- `conversations.create`: `name` (lowercase letters, digits, `-`, `_`, max 80), `is_private`. Response `{channel}`. Errors `name_taken`, `invalid_name*`, `restricted_action`.
- `conversations.open`: `users` (csv, 1 to 8 ids), `return_im=true`. Response `{channel{id}}`.
- `conversations.mark`: `channel`, `ts`. Marking unread sends the ts just before the chosen message (inferred, not documented). Advised spacing between calls.
- `files.list`: `count`, `page`, optional `user`, `types`. Response `{files[], paging}`.

## Phase 7: content features

Collected 2026-12-19 from public sources only. No call was made against a real workspace. Same transport as above (`POST https://<ws>.slack.com/api/<method>`, form body with `token`, `d` cookie). The web client adds `_x_reason`, `_x_mode=online`, `_x_sonic=true`, `_x_app_name=client` (all optional, SLK captures) and sends multipart bodies; url-encoded works too.

Source keys (tags in lines: `doc` documented, `cap` captured from the real web client by a third party, `bundle` read from Slack's shipped JS, `inf` inferred, `unconf` no public source):
- `docs`: `https://docs.slack.dev/reference/methods/<method>`.
- `SL`: `ankarhem/slackless` `docs/research/api-files.md`, `api-messaging.md`, `api-users.md`, `api-reactions-saved.md` (cite code of mautrix/slack, beeper/slackgo, emacs-slack, wee-slack, slackdump).
- `SLK`: `gammons/slk` `internal/slack/{forward,upload,drafts,delete_attachment,custom_status}.go`, `internal/slack/testdata/*.json` (HAR-style captures), `docs/superpowers/specs/*`.
- `CL`: `some-du6e/clack` `docs/{FILES,COMPOSER,MESSAGES,CHANNELS,PREFS}-AUDIT.md`, `docs/EMBEDS.md`, `internal/ui/popups/*.go` (read from the 2026 web bundle, builds a84662d2d135, 859cadc0e0ab, 4d0c78085232; a rival client, treat as secondary).
- `DM`: `3kh0/slack-datamine` `build/api-args.txt`, `build/rtm-events.txt` (args and event names found in client build 140937, 2026-12-19). Names only, no shapes.
- `ES`: `emacs-slack/emacs-slack`. `WS`: `wee-slack/wee-slack`. `HELP`: `https://slack.com/help/articles/<id>`.

### Files: upload

Web client flow (SL api-files, CL FILES-AUDIT, mautrix/slack): `files.getUploadURL` -> POST bytes -> `files.completeUpload` (no channel, eager, at attach time) -> wait for `file_created` -> `files.share` on send. All private. The documented pair `files.getUploadURLExternal` + `files.completeUploadExternal` also works with xoxc (ES, WS 2.x, slack-go via SLK `upload.go`, mautrix fallback). DM lists `files.getUploadURL` (alt_txt, client_context_team_id, filename, length, snippet_type, subtype) and `files.uploadExternal` (blocks, broadcast, channels, initial_comment, link, thread_ts, title) as client args, not the documented pair.

`files.getUploadURLExternal` (doc)
- Params: `filename`, `length` (bytes, min 1), `alt_txt` (max 1000, else `alt_txt_too_large`), `snippet_type`. Tier 4.
- Response: `{ok, upload_url ("https://files.slack.com/upload/v1/..."), file_id}`.
- Errors: `file_uploads_disabled`, `file_uploads_except_images_disabled`, `file_upload_size_restricted`, `file_type_not_allowed`, `alt_txt_too_large`, `access_denied`, `enterprise_is_restricted`, `user_is_external_guest`.
- Private twin `files.getUploadURL`: same plus `subtype` (`slack_audio`, `slack_video` presumed) and `client_context_team_id`; response key is `file` (not `file_id`). `cap`-grade (beeper/slackgo), SL.

Upload POST to `upload_url` (doc + SL)
- Host `files.slack.com`, URL as returned, never rewritten. Body: multipart/form-data with one part `file` (filename set), or a raw body (`application/octet-stream`) for the External slot.
- Auth: none needed (the URL is signed). The web client's XHR sends no cookie. ES sends Bearer plus cookie and slack-go sends Bearer, both work. Recommend sending nothing.
- Success: HTTP 200, body ignored (`OK - <n>`). Any other status is a failure. No server progress: measure bytes written.

`files.completeUploadExternal` (doc, Tier 4)
- Params: `files` JSON `[{"id":"F..","title":".."}]` (required), `channel_id`, `thread_ts` (parent, one channel only), `initial_comment` (text), `blocks` (ignored when `initial_comment` is set), `channels` (csv, up to 100), `username`/`icon_*` (bots only).
- Response: `{ok, files:[{id,title}]}`; real answers carry full file objects (`shares.private|public[<channel>][0].ts` gives the message ts). Call once; without it the upload is discarded.
- Several files plus text as one message: one `getUploadURLExternal` + POST per file, then ONE complete with every id, one `channel_id`, `initial_comment` as the text, `thread_ts` for a reply (SLK `upload.go`: that single call is what makes one message instead of one per file).
- No `reply_broadcast`/`broadcast` here. Errors: `file_not_found`, `channel_not_found`, `blocked_file_type`, `file_upload_quota_exceeded`, `file_update_failed`, `invalid_blocks`, Slack Connect `slack_connect_*` file errors.

Web-only share step: `files.share` (cap via clack/SL, private): `files` (csv ids in order), `channel`, `thread_ts`, `broadcast`, `blocks` (rich_text; `[]` when none), `comment`, `client_msg_id`, `resharing_aware=true`, `skip_dlp_user_warning=false`, `from_share_modal=false`. Response `{ok, file_msg_ts}` (SL notes clack also reads `ts`). `files.edit` (`file`, `title`, `alt_txt`) renames a pending file; arg names partly inferred.

Gateway: `file_created {file_id, file{id}, user_id}` (processing done), `file_change`, `file_shared {channel_id, file_id, user_id}`, `file_deleted`. A message can arrive first with stub files (empty mimetype/filetype, size 0): refetch `files.info` on `file_change`; poll after 7.5 s doubling to 30 s if no event (CL).

Recommendation: the documented pair. Same behaviour for several files, text and thread in one message, no cookie on the upload, no wait for `file_created`. Cost: no rich_text blocks with the text (`blocks` only when there is no comment), no `broadcast`, no optimistic echo by `client_msg_id`. Move to the web flow only if those are needed.

### Unfurls and bot content

Message `attachments[]` (doc legacy attachments; extra fields CL `internal/slack/types.go`, DM). Every field optional.
- Text: `id` (1-based position, renumbered after a removal), `fallback`, `pretext`, `title`, `title_link`, `text`, `footer`, `footer_icon`, `ts` (int or string), `mrkdwn_in[]`, `color` (hex without `#`, or `good|warning|danger`).
- Link unfurl: `from_url`, `original_url`, `service_name`, `service_icon`, `service_url`, `is_app_unfurl`, `app_id`, `app_unfurl_url`, `bot_id`, `hidden`, `media_type`, `video_html`, `audio_html`, `other_html`, `image_bytes`.
- Author: `author_name`, `author_icon`, `author_link`, `author_subname`.
- Media: `image_url`, `image_width`, `image_height`, `thumb_url`, `thumb_width`, `thumb_height`. Images go through the `slack-imgs.com` proxy (SL).
- `fields[]`: `{title, value, short}`. `blocks[]` inside an attachment (v2 card), `files[]`, `actions[]` (ignore).
- Message permalink unfurl / forward: see Forward.
- Parse leniently: one field of an unexpected type must not drop the whole array (CL keeps `ts`, `callback_id`, `list_record` raw).

Block Kit `blocks[]` (doc, docs.slack.dev/reference/block-kit/blocks). Render:
- `rich_text` (what the composer sends; already handled in earlier phases).
- `section`: `text` (mrkdwn or plain_text, max 3000), `fields[]` (max 10, 2000 each, two columns), `accessory` (render `image`: `image_url`, `alt_text`; other accessories ignore).
- `context`: `elements[]` max 10, image elements (`image_url`, `alt_text`) and text objects, one line.
- `divider`: a rule. `header`: `text` plain_text, max 150, large bold. `image`: `image_url` (or `slack_file`), `alt_text`, optional `title` plain_text, `image_width`/`image_height` when present.
- Ignore: `actions`, `input`, `file`, `video`, `table`, `call`; show `fallback`/`text` instead when nothing else renders.

Hide an unfurl on your own message: `chat.deleteAttachment` (web-only, `cap`-grade from ES and SLK, not re-captured)
- Params: `channel`, `ts`, `attachment` (the attachment's `id`, integer), `_x_reason=delete-single-attachment`. Own messages only. Response `{ok}` or `{ok:false,error}` (e.g. `cant_delete_message`). Slack then sends `message_changed` with the attachment gone.
- ES always sends `attachment=1`. Ids renumber after a removal: re-read the list, check the same `from_url`, never retry blindly (a lost answer is ambiguous). SLK issues no retry, 429 included.
- Not found in DM args. Composer side: `chat.removeUnfurlLink {url}` (DM name only, unconf).

Unfurls arriving later
- Server unfurls asynchronously: `chat.postMessage` returns first, then a `message` event with `subtype:"message_changed"` carries `message.attachments` (inf, SL "believed", SLK spec "assumed"; consistent with the edit schema, not captured). The `message_changed` of an unfurl has no `edited` field: do not stamp "(edited)" (SLK spec).
- Before send, the composer previews through `chat.unfurlLink {url, channel, client_msg_id}` (cap, SLK `chat_unfurl_link.json`) -> `{attachments:{<url>:{is_preview_pending, is_app_unfurl, app_unfurl_url, app_id}}}`, then gateway `unfurl_preview_updated {client_msg_id, attachments{<url>:{id, fallback, from_url, color, preview{type,title,icon_url,can_remove}, is_app_unfurl, app_id, bot_id, work_object_entity, status}}, event_ts}` (cap, SLK `ws_unfurl_preview_updated.json`). Not needed to render sent messages.
- App unfurls may be Work Objects: `work_object_entity{app_name, product_name, display_type, layouts.expanded{title,subtitle,header_title}, app_icons}`. Fall back to `fallback`/`title` text.

### Profiles and status

`users.info` (doc, Tier 4): `user` (or web extension `users` csv). Response `user{id, team_id, name, deleted, real_name, tz ("America/Los_Angeles"), tz_label, tz_offset (seconds), is_admin, is_bot, updated, profile{...}}`. `users.profile.get` (doc, Tier 4): `user`, `include_labels`; response `profile{title, phone, real_name, real_name_normalized, display_name, display_name_normalized, fields{<Xf..>:{value,alt}}, status_text, status_emoji (":name:"), status_emoji_display_info[{emoji_name,display_url,unicode}], status_expiration (unix s, 0 never), avatar_hash, pronouns, start_date, email, first_name, last_name, image_24/32/48/72/192/512, huddle_state, team}`. Real names: `real_name`; show `display_name` first, else `real_name`. Errors `user_not_found`, `user_not_visible`. `tz*` are on the user, not the profile.

`users.profile.set` (doc says xoxp; works with xoxc per WS `set_user_status` and CL, `cap`-grade)
- Params: `profile` JSON (sparse): `status_text` (max 100), `status_emoji`, `status_expiration` (unix s, 0 none). Web client also sends `status_text_canonical`, `status_duration` (`30_minutes`, `all_day`, `week`, `custom`), `ooo_message`, `status_is_dnd` (CL PREFS-AUDIT, bundle). Clear: `status_text:""`, `status_emoji:""`. A text-only status uses `:speech_balloon:` in the web client (CL).
- Response `{ok, profile}`. Tier 3.
- Scheduled status (web-only, bundle): `users.customStatus.schedule {text, emoji, text_canonical, date_scheduled, date_expire, is_dnd, ooo_message, duration:"custom"}`, `users.customStatus.deleteScheduled {custom_status_id}`; max 5 scheduled (HELP 201864558, CL).
- Recents (web-only, cap-grade SLK): `users.customStatus.list` (`statuses_count_per_section`) -> `{statuses[{text, emoji, date_created, date_expire}], scheduled_statuses[]}`.

Clear-after options (bundle, CL `actions_status.go`): Don't clear (0), 30 minutes (now+30m), 1 hour, 4 hours, Today (today 23:59:59 local), This week (this Friday 23:59:59 local, `status_duration` "week"), "Choose a start and end time" (custom range, start more than 30 s ahead goes to `users.customStatus.schedule`). Unix seconds, local zone.

Default status presets (bundle, CL `actions_status.go` `actPresets`, "Slack's enterprise defaults"): `:calendar:` In a meeting, 1 hour. `:bus:` Commuting, 30 minutes. `:face_with_thermometer:` Out sick, Today. `:palm_tree:` Vacationing, Don't clear (also pauses notifications). `:house_with_garden:` Working remotely, Today. The workspace's own list: `team.prefs.get` -> `prefs.custom_status_presets` = `[[":emoji:", text, text_canonical, duration]]`, duration in `no_expiration|all_day|30_minutes|1_hour|4_hours|week` (CL `corex.go`, bundle).

Gateway (event names in DM): `user_change {user{...profile...}}` fires on any profile edit incl. status, not on DST `tz_offset` change, not on custom fields (docs). `user_invalidated {user:{id}}`: refetch. `recent_status_changed`: refresh recents. `user_status_changed` and `user_profile_changed` are in WS/slack-go (SL) but absent from DM's web client list: handle all, key on `user.id`. Status shows `status_emoji` only when `status_expiration` is 0 or in the future: expire locally.

### Pins

- `pins.add {channel, timestamp}` (doc, Tier 2; web client also sends `reason:"pin-message"`, CL). Response `{ok}`. Errors `already_pinned` (treat as done), `bad_timestamp`, `channel_not_found`, `not_pinnable`, `permission_denied`, `too_many_pins` (100 per channel, CL), `file_not_found`.
- `pins.remove {channel, timestamp}` -> `{ok}`; `no_pin` (treat as done).
- `pins.list {channel}` (doc, Tier 2) -> `{ok, items[]}`, item `{type:"message", channel, created (unix s), created_by, message{ts, text, user, type, permalink, pinned_to[channel ids], ...}}`; also `type:"file"|"file_comment"` (skip file_comment). Newest first as returned (CL).
- Message field `pinned_to: ["C.."]` (doc). The web client also reads `pinned_info{pinned_by, pinned_ts}` (CL, bundle, shape inf).
- Gateway `pin_added`/`pin_removed`: `{user, channel_id, item{type, channel, created, created_by, message{...}}, has_pins, event_ts}` (docs: has_pins on removed; SL: field is `channel_id`, not `channel`). Prepend on add, remove by `message.ts` on remove.

### Bookmarks

- `bookmarks.list` (doc, Tier 3): documented `channel_id`, `include_folders`. Web client sends `channel` (not `channel_id`), `include_folders=true`, `include_legacy_workflows=true` (cap, SL slackdump, DM). Send both `channel` and `channel_id`: unconf whether either alone works.
- Response `{ok, bookmarks[]}`: `{id ("Bk.."), channel_id, title, link, emoji (":name:" or null), icon_url, type ("link", "message", "file", "local_folder", "shortcut"), entity_id, parent_id (null or folder id), rank, date_created, date_updated, last_updated_by_user_id, last_updated_by_team_id, shortcut_id, app_id, app_action_id, image_url}`. Max 100 per channel. Order by `rank` (string).
- `bookmarks.add` (doc, Tier 2): `channel_id`, `title` (max 256), `type=link`, `link` (max 2048), `emoji`, `entity_id`, `parent_id`, `access_level`. Web client: `channel`. Response `{ok, bookmark}`. Errors `too_many_bookmarks`, `permission_denied`, `channel_not_found`, `file_already_added`, `restricted_action`, `too_many_tabs` (15 folders).
- `bookmarks.edit` (doc, Tier 2): `channel_id`, `bookmark_id`, `title`, `link`, `emoji` (`""` clears). Web client args: `bookmark`, `channel`, `emoji`, `link`, `title`, `type` (cap-grade CL). Response `{ok, bookmark}`.
- `bookmarks.remove` (doc, Tier 2): `channel_id`, `bookmark_id`. Web client: `{channel, bookmark, type}` (CL, DM). Response `{ok}`. Param naming conflict (documented `*_id` vs web client bare names): send both until a live call settles it.
- `bookmarks.reorder` (web-only, DM args): `bookmark_type, center, channel, entity_id, left, parent_id, right`. Not needed.
- Gateway: `bookmark_added`, `bookmark_updated`, `bookmark_removed` (names in DM; fields unconf, assumed `{channel_id, bookmark{...}}` with the same bookmark object; on removed maybe only `bookmark_id`. Refetch the channel list on any of them).
- Current client shows pins and folders as channel tabs ("Pins" tab, folder tabs), not a bar, in the 2026 bundle (CL CHANNELS-AUDIT). A bar still exists as a layout class `p-message_pane--with-bookmarks-bar`.

### Forward

- Web client (cap, SLK `chat_share_message.json`, `forward.go`): `chat.shareMessage` (private). Params: `channel` (source), `timestamp` (source ts, a reply's own ts), `share_channel` (destination), `client_msg_id` (UUID), `text` (note, `""` for none), `blocks` (rich_text note; DM lists it too), `file_ids`, `pending_slug_urls="[]"`, `skip_dlp_user_warning="false"`, `_x_reason=sendShareMessage`. Response `{ok, channel, ts}` (ts of the new message). ES sends `blocks` for the note.
- Works on Enterprise Grid where `chat.getPermalink` fails with `enterprise_is_restricted` (SLK).
- Contradiction: clack's dialog posts note plus permalink as a normal message (Slack unfurls it), SLK captured `chat.shareMessage`. Use `chat.shareMessage`; fall back to `chat.postMessage` with the permalink in `text` on `unknown_method`-class errors.
- Receiving side: the new message has no `text` or the note; `attachments[]` holds one card: `is_share:true` and `is_msg_unfurl:true`, `channel_id`, `channel_name`, `channel_team`, `from_url` (permalink), `original_url`, `author_id`, `author_name`, `author_subname`, `author_icon`, `author_link`, `ts` (source message ts), `text` (plain), `fallback`, `footer` ("Posted in #channel"), `msg_subtype`, `message_blocks[{team, channel, ts, message{blocks}}]` (source rich_text), `files[]`, `is_reply_unfurl` ("From a thread in"), `is_thread_root_unfurl`. Sources: CL `types.go`, WS `slack_message.py`/`.pyi` (`is_msg_unfurl`, `channel_id`, `footer`), emacs-slack `slack-shared-message` (`channel_id`, `channel_name`, `from_url`). Render the card from `message_blocks[0].message.blocks` when present, else `text`. `message_blocks` inner field names beyond `message.blocks` are inf.
- Pasted-permalink unfurls produce the same attachment with `is_msg_unfurl` but without `is_share`.

### Copy link

- `chat.getPermalink {channel, message_ts}` (doc, special rate limit "hundreds per minute") -> `{ok, channel, permalink}`. Error `channel_not_found`, `message_not_found`, Grid `enterprise_is_restricted`.
- Build locally instead (SLK `slackurl`): `https://<ws>.slack.com/archives/<C>/p<ts without dot>`; a reply adds `?thread_ts=<parent ts with dot>&cid=<C>`. `p` value is seconds then 6 digits micros (`1358546515.000008` -> `p1358546515000008`). Host: the workspace URL (auth.test `url`), https only, `*.slack.com`.
- The key `L` for copy link is not in the shortcut list (HELP 201374536): Copy link is a menu item.

### Scheduled messages

- Documented: `chat.scheduleMessage {channel, post_at (unix s), text, blocks, attachments, thread_ts, reply_broadcast, unfurl_*, metadata}` (doc, Tier 3) -> `{ok, channel, scheduled_message_id ("Q.."), post_at, message}`. Limits: 120 days (`time_too_far`), past `time_in_past`, 30 per 5 minutes per channel (`restricted_too_many`), `message_limit_exceeded`. `chat.scheduledMessages.list {channel, cursor, latest, limit, oldest}` -> `{ok, scheduled_messages[{id, channel_id, post_at, date_created, text}], response_metadata.next_cursor}`; doc: returns only messages scheduled via `chat.scheduleMessage` with the same token. `chat.deleteScheduledMessage {channel, scheduled_message_id}` -> `{ok}`.
- Whether a session token works for the documented trio: unconf (no source calls them with xoxc; docs list `chat:write`).
- What the web client does (bundle/inf): scheduling is a draft. `drafts.create` with `date_scheduled` (unix s), `is_from_composer=true`, `destinations=[{channel_id[, thread_ts, broadcast]}]`, `blocks` (rich_text), `client_msg_id`, `attachments`, `file_ids` (DM args; CL "schedule_send"; SLK `ScheduleDraft`, request shape inferred and uncaptured). Response `{ok, draft{id, date_created, date_scheduled, destinations, blocks, file_ids, is_sent, is_deleted, last_updated_ts}, files}`. Edit/reschedule `drafts.update {draft_id, client_last_updated_ts, date_scheduled, ...}`, delete `drafts.delete {draft_id, client_last_updated_ts}`, list `drafts.list {is_active:true, limit:25, next_ts}` (cap, SLK; scheduled ones have `date_scheduled != 0`; sent have `is_sent`). Errors: `draft_update_invalid`, `draft_delete_invalid`, `attached_draft_exists`, `draft_has_conflict`.
- Gateway: `draft_create`, `draft_update`, `draft_delete`, `draft_send` (names in DM; fields unconf. SLK: no frames captured).
- Limits in the custom time dialog: 5 minutes to 120 days ahead (CL bundle). The 2023 help says a thread reply cannot be scheduled; the 2026 help omits it; drafts destinations take `thread_ts` (SLK). Unconf.
- Recommend: web path (drafts) because the Scheduled tab shows it and `chat.scheduledMessages.list` would not. If drafts fail in the first live probe, use the documented trio.

### Reminders and Later

- `reminders.add {text, time, user}` (doc, Tier 2): `time` unix s, seconds from now (within 24 h) or natural language; `recurrence`; `user` ignored for user tokens; response `{ok, reminder{id ("Rm.."), creator, user, text, recurring, time, complete_ts}}`. Retired for the Later feature in 2023: docs changelog `https://docs.slack.dev/changelog/2023-07-its-later-already-for-stars-and-reminders` ("degraded or useless"). Cannot attach a message.
- "Remind me about this" on a message today: `saved.add` with `date_due` (the item goes into Later, shown under To-dos). Sources: HELP 208423427 (2023 archive: "Reminders set for messages ... saved in your Later view"; 2026: To-dos tab), SL, loafer docs, DM args (`saved.add`: client_id, date_due, description, item_detail, item_id, item_type, todo_state, ts). Not captured as a request by anyone: shape inf.
- `saved.add {item_type:"message", item_id:<channel>, ts, date_due, todo_state?, client_id?}` -> `{ok, item}`. Already saved: `saved.update {item_type, item_id, ts, date_due}` (0 clears). `date_due` is unix seconds: a captured activity item has `saved_reminder_payload.date_due 1791803337` (SLK activity spec, 2026-10-12). Gateway `saved_added {saved, client_id}`, `saved_updated`, `saved_deleted`, `saved_due` (fires when due), `saved_clear`. Activity feed item type `saved_reminder` carries no text and no message ref.
- Remind-me submenu times: unconf (no public source lists them). Help says "Choose a time from the list or Custom". Default time for day-level reminders is a pref (`reminder_notification_time`, "H:MM", e.g. "9:00"; help: 09:00 local). Assume rows In 20 minutes, In 1 hour, In 3 hours, Tomorrow, Next week, Custom, to verify with one screenshot.

### Quick reactions

- Hover toolbar shows quick reactions before Add reaction when the pref is on, then Add reaction, Reply in thread, Forward, Save, More (CL MESSAGES-AUDIT). The chips are "use frequently used": the first three of the frequently-used list (CL EMOJI-PICKER).
- Frequently-used list: pref `frecency` (JSON string, `{id:"E"+unicode|name, count, visits[]}`; `users.prefs.get prefs=emoji_use,frecency`), else pref `emoji_use` (`{name:count}`), padded with defaults when under 5. Neither pref: `slightly_smiling_face, heart, +1, 100, bug`. Written back by the client with `users.prefs.set name=frecency` (throttled 60 s); a client that only reads is fine.
- Contradiction: SL (gist) says the chips come from `search.autocomplete.topEmojis` at boot ("white_check_mark / eyes / raised_hands", server-personalised). Unconf which wins today. Use `frecency`/`emoji_use` with the defaults list above (bundle-sourced).
- Add reaction: `reactions.add {channel, timestamp, name}` (existing).

### Shortcuts (HELP 201374536, fetched 2026-12-19)

- Message focused, single keys: E edit, Delete delete, T or Right open thread, F forward, P pin or unpin, A save (Later), U mark unread from here, M create a reminder, R add reaction. There is no key for Copy link.
- Mac: Cmd+Shift+Y set status, Cmd+O upload a file (desktop app only), Cmd+Shift+Enter new snippet. Windows and Linux: Ctrl+Shift+Y, Ctrl+O. No Cmd+U.
- Send button split: arrow beside the send icon opens "Schedule message" (tooltip "Schedule for later", CL). Rows by time of week (CL bundle, `getScheduledSendMenuOptions`): Tue to Fri before 8:00 "Later today at 9:00 AM"; 8:00 to noon "Later today at 1:00 PM"; Tue to Thu afternoon "Tomorrow at 9:00 AM"; each followed by "Monday at 9:00 AM" ("Next Monday at 9:00 AM" on Mondays); Fri afternoon to Sun: Monday only; then "Custom time". With the `updated_scheduled_sends_desktop` experiment "Tomorrow at 9:00 AM" is always offered. The task's simpler list (Tomorrow at 9:00 AM, Monday at 9:00 AM, Custom time) matches the weekday-afternoon case.
