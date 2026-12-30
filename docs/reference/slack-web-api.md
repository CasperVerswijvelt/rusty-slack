# Slack web API shapes used in phase 5

Collected 2026-12-19 from public sources only. Checked against a real workspace on 2026-12-20: see "Confirmed live (2026-12-20)" at the end, which wins over the guessed sections. Undocumented methods are web-client only, so parsing is lenient: every field optional, unknown fields ignored. Transport for all: `POST https://<ws>.slack.com/api/<method>`, form body with `token`, plus the `d` cookie (the existing `Client::call`).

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
- `type`: `standard` (custom), `channels`, `direct_messages`, `recent_apps`, `stars`, `slack_connect`, `salesforce_records`, `temporary_channels` (seen live), `agents`, `user_group`. Unknown types are kept and treated like `standard`.
- Order: linked list through `next_channel_section_id`; the head is the section nobody points to.
- `channel_ids_page.channel_ids` holds active ids only. No method pages it further (unknown).
- Enterprise Grid member token: error `team_is_restricted`.

`users.channelSections.create`: `name` (required), `emoji` (required, "" allowed). Response `{ok, channel_section_id}`.

`users.channelSections.set` (rename): `channel_section_id`, `name`, `emoji`. Omitted keys are cleared, so always send both. Response `{ok}`. `update`, `edit`, `rename` are `unknown_method`.

`users.channelSections.delete`: `channel_section_id`. Response `{ok}`.

`users.channelSections.channels.bulkUpdate`: form fields `insert` and `remove`, each a JSON string `[{"channel_section_id":"L...","channel_ids":["C..."]}]`. A move sends both in one call (insert into a channel already in a section is ignored otherwise). Omit an empty field. Response `{ok}` even if nothing moved.

`stars.add` answers `already_starred` and `stars.remove` `not_starred` when there is nothing to change (documented: `https://docs.slack.dev/reference/methods/stars.add`, `stars.remove`).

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
- Unverified live: pref key names and values (the redaction hid them; only types were seen).

## Threads view (undocumented)

`subscriptions.thread.getView`: `limit`, `fetch_threads_state=true`, `priority_mode=all`, `current_ts` (paging: the `latest_reply` of the last thread on the previous page; echoing `max_ts` repeats page 1).
- Response: `{ok, total_unread_replies, new_threads_count, has_more, max_ts, threads[]}`.
- Thread: `root_msg` (message with `channel`, `ts`, `thread_ts`, `last_read`, `subscribed`, `latest_reply`, `reply_count`), `latest_replies[]`. No `unread_replies` key live (all sampled threads were read): count the latest replies newer than `last_read`.

`subscriptions.thread.mark`: `channel`, `thread_ts`, `ts`, `read` (1 or 0). Response `{ok}`.

Gateway: `thread_marked`, `thread_subscribed` with `subscription{channel, thread_ts, active, last_read, date_create}`.

## Activity (undocumented)

`activity.feed`: `types` (csv, e.g. `at_user,at_user_group,at_channel,at_everyone,keyword,thread_v2,message_reaction`), `mode=chrono_v1`, `limit` (20 to 50), `cursor`, optional `unread_only`.
- Response: `{ok, items[], response_metadata.next_cursor}`.
- Item: `is_unread`, `feed_ts`, `key` (e.g. `thread_v2-C...-<ts>`), `item{type, ...}`.
  - Mentions (`at_*`, `keyword`): `item.message{ts, channel, author_user_id, thread_ts, is_broadcast}`.
  - `thread_v2`: `item.bundle_info.payload.thread_entry{channel_id, thread_ts, latest_ts, unread_msg_count}`.
  - `message_reaction`: `item.message{...}` plus `item.reaction{user, name}`.
- Bodies are not in the feed (unverified live: the `messages.list` recording came back empty): hydrate with `messages.list` (`message_ids` JSON `[{"channel":"C..","timestamps":["ts"]}]`, `org_wide_aware=true`; response `messages_data{<channel>:{messages[]}}`; at most about 8 channels per call, else `too_many_channels`).

`unread_only` is a guess and never sent: the Unreads switch filters the loaded items by `is_unread`, which is confirmed live.

`activity.markRead`, `activity.markUnread`: `entries` JSON `[{"type","key","feed_ts"}]`, all three required. Response `{ok}`.

## Saved for later (undocumented)

`saved.list`: `filter` (`saved` in progress, `completed`, `archived`), `limit` (50), `cursor`, `include_tombstones=true`.
- Response: `{ok, saved_items[], counts{uncompleted_count, total_count, ...}, response_metadata.next_cursor}`.
- Item: `item_id` (channel id), `item_type` ("message"), `ts`, `date_created`, `date_due` (0 none), `date_completed`, `is_archived`, `state`.

`saved.add`: `item_type=message`, `item_id`, `ts`, optional `date_due`. Response `{ok, item}`.
`saved.update`: `item_type`, `item_id`, `ts`, and `mark` (`completed`, `uncompleted`) or `date_due` (0 clears). Response `{ok, item}`.
`saved.delete`: `item_type`, `item_id`, `ts`. Response `{ok}`.
Gateway: `saved_added`, `saved_updated`, `saved_deleted` (fields not confirmed).

Tabs of Later, added 2026-12-24:
- Public, not checked on an account (`https://github.com/korotovsky/slack-mcp-server` README and `pkg/provider/edge/saved.go`): the `filter` values above; the response counts `uncompleted_count`, `completed_count` and `archived_count`; `saved.clearCompleted` exists (not used).
- Confirmed live: `saved_items[]` has `date_completed`, `is_archived` and `state`; `saved.update` `mark=completed` and `uncompleted`; `saved.delete`.
- Guess, never sent: any `saved.update` `mark` that archives or unarchives an item.

The documented `todos.*` (changelog 2026-12-07) needs a user token with `todos:*` scopes; not confirmed for a session token, so not used.

## Counts

`client.counts` (already used) also accepts `thread_counts_by_channel=true`; the response has `threads{has_unreads, mention_count}` and `channels[]`, `mpims[]`, `ims[]` with `id`, `last_read`, `latest`, `mention_count`, `has_unreads`.

Mark all read: no single web method confirmed. Clients loop `conversations.mark` over the unread conversations.

## Documented

- `conversations.list`: `types` (csv `public_channel,private_channel,mpim,im`), `exclude_archived`, `limit` (max 999, 200 advised), `cursor`. Response `{channels[], response_metadata.next_cursor}`; channel has `id`, `name`, `is_private`, `is_general`, `is_archived`, `is_member`, `num_members`, `topic{value}`, `purpose{value}`, `created`.
- `conversations.join`: `channel`. Response `{channel}`.
- `conversations.leave`: `channel`. Response `{ok}`; `not_in_channel` is not an error to show; `cant_leave_general`.
- `conversations.create`: `name` (lowercase letters, digits, `-`, `_`, max 80), `is_private`. Response `{channel}`. Errors `name_taken`, `invalid_name*`, `restricted_action`.
- `conversations.open`: `users` (csv, 1 to 8 ids), `return_im=true`. Response `{channel{id}}`. With `channel` (the id of a DM or group DM) in place of `users` it resumes that one: used to open a closed conversation again, whose members may not be known. Unverified with a web session.
- `conversations.close`: `channel` (a DM or group DM). Response `{ok}`, with `no_op` and `already_closed` when it was closed before (not an error). Tier 2, 20+ per minute. Unverified with a web session: that `im_close` or `mpim_close` comes back over the gateway, and that a new message opens it again.
- `conversations.mark`: `channel`, `ts`. Marking unread sends the ts just before the chosen message (inferred, not documented). Advised spacing between calls.
- `files.list`: `count`, `page`, optional `channel`, `user`, `types` (all, spaces, snippets, images, gdocs, zips, pdfs). Response `{files[], paging{count,total,page,pages}}`. Sort order not stated: we sort by `created`. A file has `mode`, `permalink`, `is_external` and `shares.{public,private}.<channel>[]{ts,thread_ts}`.
- `files.info`: `file`. Response `{file}`, used for where a file was shared.
- `search.files`: `query`, `page`, `count`, `sort`, `sort_dir`. Unverified live.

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

Snippets (doc: `files.getUploadURLExternal` and the file object page, read 2026-12-24)
- `snippet_type` is the "Syntax type of the snippet being uploaded". Errors `unknown_snippet_type` and `snippet_too_large` (the `length` is over 1 MB). The other calls are the same as for a file.
- The accepted ids are not listed there. We send `filetype` values of the file object (`text`, `python`, `csharp`, ...), whose list is "not limited to" the ones shown. TypeScript is not in it.
- Snippet file objects: `mode` `snippet`, `editable`, `edit_link`, `preview` (a few truncated lines of plain text), `preview_highlight` (HTML), `lines` (all), `lines_more` (not in the preview).
- We take 1 MB as 1,048,576 bytes of UTF-8. After `unknown_snippet_type` we ask once more without the type. The title sent is the file name, extension included.
- To record with a probe (nothing here was tried on a workspace):
  1. Does a file sent with `snippet_type` come back with `mode` `snippet`, and is its `filetype` the type sent?
  2. Which ids of `SNIPPET_TYPES` (`crates/core/src/snippet.rs`) are accepted, and is `typescript`?
  3. Do `preview`, `lines` and `lines_more` come back, in the answer of `files.completeUploadExternal` or only later?
  4. Does the title keep its extension, and what do the official clients show?
  5. Is a snippet of exactly 1,048,576 bytes accepted, and is white space alone?
  6. What does a second `files.completeUploadExternal` of the same file id answer?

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
- `section`: `text` (mrkdwn or plain_text, max 3000), `fields[]` (max 10, 2000 each, two columns), `accessory` (render `image`: `image_url`, `alt_text`; an interactive element as in `actions`).
- `context`: `elements[]` max 10, image elements (`image_url`, `alt_text`) and text objects, one line.
- `divider`: a rule. `header`: `text` plain_text, max 150, large bold. `image`: `image_url` (or `slack_file`), `alt_text`, optional `title` plain_text, `image_width`/`image_height` when present.
- `actions`: `elements[]`. `button` (`text`, `url`, `value`, `style` `primary` or `danger`, `confirm`), `static_select` (`placeholder`, `options[]`, `initial_option`) and `overflow` (`options[]`, each with an optional `url`) become controls; any other element is a disabled control with a label. Two kinds of control are live: a link button or overflow option with an `https`, `http` or `mailto` URL, and a button in an attachment of an app ephemeral message ("App ephemerals" below) with no link or confirm dialog. Only that second kind sends a press to the app. Every other control draws disabled. Controls never replace the message's `text`.
- An update with `text` and no `blocks` removes the old blocks; one without `attachments` keeps the old attachments (doc, docs.slack.dev/reference/methods/chat.update).
- Ignore: `input`, `file`, `video`, `table`, `call`; show `fallback`/`text` instead when nothing else renders.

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
- Profile fields (doc, read 2026-12-24): only the changed keys, such as `real_name` (max 50), `display_name` (max 80), `title`, `phone`; custom ones as `fields{<Xf..>:{value,alt}}` (`text`, `link`, `alt` 256; `long_text` 5000; `options_list` one of `possible_values`; `date` `YYYY-MM-DD`; `user` up to 25 comma separated ids; `tags`). The answer is the complete profile. A token may update one user 10 times a minute. Errors: `reserved_name`, `name_not_allowed` (URL in a name), `invalid_starts_with_at`, `username_same`, `not_admin`, `no_permission`, `permission_denied`, `cannot_update_admin_user`, `org_login_required`, `invalid_profile`, `profile_set_failed`, `partial_profile_set_failed`, `too_long`, `ratelimited`.
- Unclear: the usage notes say that beyond usernames and display names "you must use a token that was generated by an Owner or Admin", in a paragraph about changing other people, and that org users cannot change their own profile details. They do not say whether a member may set their own title, phone or names with a session token, or whether a partial `fields` map leaves the other custom fields alone.
- Params: `profile` JSON (sparse): `status_text` (max 100), `status_emoji`, `status_expiration` (unix s, 0 none). Web client also sends `status_text_canonical`, `status_duration` (`30_minutes`, `all_day`, `week`, `custom`), `ooo_message`, `status_is_dnd` (CL PREFS-AUDIT, bundle). Clear: `status_text:""`, `status_emoji:""`. A text-only status uses `:speech_balloon:` in the web client (CL).
- Response `{ok, profile}`. Tier 3.
- Scheduled status (web-only, bundle): `users.customStatus.schedule {text, emoji, text_canonical, date_scheduled, date_expire, is_dnd, ooo_message, duration:"custom"}`, `users.customStatus.deleteScheduled {custom_status_id}`; max 5 scheduled (HELP 201864558, CL).
- Recents (web-only, cap-grade SLK): `users.customStatus.list` (`statuses_count_per_section`) -> `{statuses[{text, emoji, date_created, date_expire}], scheduled_statuses[]}`.

`users.profile.get`, more (doc, read 2026-12-24): GET or form. `email` may be missing (the workspace can hide it). `fields` may be `null`, an empty array or missing. `include_labels` heavily rate limits the call: never send it.

`team.profile.get` (doc, Tier 3, read 2026-12-24): form, `visibility` `all` (default), `visible` or `hidden`. Response `profile{fields[{id, ordering, label, hint, type (date|link|long_text|options_list|tags|text|user), possible_values|null, options{is_scim,is_protected}, is_hidden, section_id}], sections[{id, label, order, is_hidden, section_type}]}`.

`usergroups.users.list` (doc, Tier 2, read 2026-12-24): form, `usergroup`; response `users[ids]`. Errors `no_such_subteam`, `plan_upgrade_required`.

`conversations.members` with a `limit` of at most 200, as the docs advise (default 100).

Clear-after options (bundle, CL `actions_status.go`): Don't clear (0), 30 minutes (now+30m), 1 hour, 4 hours, Today (today 23:59:59 local), This week (this Friday 23:59:59 local, `status_duration` "week"), "Choose a start and end time" (custom range, start more than 30 s ahead goes to `users.customStatus.schedule`). Unix seconds, local zone.

Default status presets (bundle, CL `actions_status.go` `actPresets`, "Slack's enterprise defaults"): `:calendar:` In a meeting, 1 hour. `:bus:` Commuting, 30 minutes. `:face_with_thermometer:` Out sick, Today. `:palm_tree:` Vacationing, Don't clear (also pauses notifications). `:house_with_garden:` Working remotely, Today. The workspace's own list: `team.prefs.get` -> `prefs.custom_status_presets` = `[[":emoji:", text, text_canonical, duration]]`, duration in `no_expiration|all_day|30_minutes|1_hour|4_hours|week` (CL `corex.go`, bundle).

Gateway (event names in DM): `user_change {user{...profile...}}` fires on any profile edit incl. status, not on DST `tz_offset` change, not on custom fields (docs). `user_invalidated {user:{id}}`: refetch. `recent_status_changed`: refresh recents. `user_status_changed` and `user_profile_changed` are in WS/slack-go (SL) but absent from DM's web client list: handle all, key on `user.id`. Status shows `status_emoji` only when `status_expiration` is 0 or in the future: expire locally.

### Away, status and pause (read 2026-12-24)

- Help article `https://slack.com/help/articles/201864558`: the menu says "Set yourself as away" and "Set yourself as active". You show as away after 30 minutes without activity in the desktop app. A status can "Pause notifications to turn off notifications until your status clears". The emoji shows beside the name wherever the name shows, and hovering it on desktop shows the whole status. Up to five statuses can be scheduled.
- `users.getPresence` (doc, `https://docs.slack.dev/reference/methods/users.getPresence`): without `user` it answers for yourself with `presence` plus `online`, `auto_away`, `manual_away`, `connection_count` and `last_activity`.
- docs.slack.dev, page "user-presence-and-status": a status set by hand "will persist between connections". The server's own rule there is 10 minutes, which conflicts with the help article's 30. `presence_change` events arrive only for ids subscribed with `presence_sub`.
- Guesses, not from a source: that clearing a status early also resumes notifications; which statuses count as recent and how many; the wording Slack shows when hovering the emoji.

**What a probe must record** (web client; not done):

1. `users.profile.set` body with "Pause notifications" ticked: `status_is_dnd`, `status_duration`, any `dnd.*` call beside it, and the gateway events after; then the same when the status is cleared early, and with "Don't clear".
2. `users.customStatus.schedule`, `.list`, `.deleteScheduled`: full request bodies, answers, errors, events (`recent_status_changed`).
3. `team.prefs.get` `custom_status_presets` for a team with its own suggestions.
4. `users.getPresence` for self with away by hand, automatic, and active; whether `manual_presence_change` arrives after our own `users.setPresence`; what the web client sends as activity (tickle or other) and whether this app shows as away after 10 minutes.

### Pins

- `pins.add {channel, timestamp}` (doc, Tier 2; web client also sends `reason:"pin-message"`, CL). Response `{ok}`. Errors `already_pinned` (treat as done), `bad_timestamp`, `channel_not_found`, `not_pinnable`, `permission_denied`, `too_many_pins` (100 per channel, CL), `file_not_found`.
- `pins.remove {channel, timestamp}` -> `{ok}`; `no_pin` (treat as done).
- `pins.list {channel}` (doc, Tier 2; item fields unverified live, the sampled lists were empty) -> `{ok, items[]}`, item `{type:"message", channel, created (unix s), created_by, message{ts, text, user, type, permalink, pinned_to[channel ids], ...}}`; also `type:"file"|"file_comment"` (skip file_comment). Newest first as returned (CL).
- Message field `pinned_to: ["C.."]` (doc). The web client also reads `pinned_info{pinned_by, pinned_ts}` (CL, bundle, shape inf).
- Gateway `pin_added`/`pin_removed`: `{user, channel_id, item{type, channel, created, created_by, message{...}}, has_pins, event_ts}` (docs: has_pins on removed; SL: field is `channel_id`, not `channel`). Prepend on add, remove by `message.ts` on remove.

### Bookmarks

- `bookmarks.list` (doc, Tier 3): documented `channel_id`, `include_folders`. Web client sends `channel` (not `channel_id`), `include_folders=true`, `include_legacy_workflows=true` (cap, SL slackdump, DM). Send both `channel` and `channel_id`: unconf whether either alone works.
- Response `{ok, bookmarks[]}` (item fields unverified live, the sampled list was empty): `{id ("Bk.."), channel_id, title, link, emoji (":name:" or null), icon_url, type ("link", "message", "file", "local_folder", "shortcut"), entity_id, parent_id (null or folder id), rank, date_created, date_updated, last_updated_by_user_id, last_updated_by_team_id, shortcut_id, app_id, app_action_id, image_url}`. Max 100 per channel. Order by `rank` (string).
- `bookmarks.add` (doc, Tier 2): `channel_id`, `title` (max 256), `type=link`, `link` (max 2048), `emoji`, `entity_id`, `parent_id`, `access_level`. Web client: `channel`. Response `{ok, bookmark}`. Errors `too_many_bookmarks`, `permission_denied`, `channel_not_found`, `file_already_added`, `restricted_action`, `too_many_tabs` (15 folders).
- `bookmarks.edit` (doc, Tier 2): `channel_id`, `bookmark_id`, `title`, `link`, `emoji` (`""` clears). Web client args: `bookmark`, `channel`, `emoji`, `link`, `title`, `type` (cap-grade CL). Response `{ok, bookmark}`.
- `bookmarks.remove` (doc, Tier 2): `channel_id`, `bookmark_id`. Web client: `{channel, bookmark, type}` (CL, DM). Response `{ok}`. Param naming conflict (documented `*_id` vs web client bare names): send both until a live call settles it.
- `bookmarks.reorder` (web-only, DM args): `bookmark_type, center, channel, entity_id, left, parent_id, right`. Their values are unknown: not sent (see "Channel admin").
- Gateway: `bookmark_added`, `bookmark_updated`, `bookmark_removed` (names in DM; fields unconf, assumed `{channel_id, bookmark{...}}` with the same bookmark object; on removed maybe only `bookmark_id`. Refetch the channel list on any of them).
- Current client shows pins and folders as channel tabs ("Pins" tab, folder tabs), not a bar, in the 2026 bundle (CL CHANNELS-AUDIT). A bar still exists as a layout class `p-message_pane--with-bookmarks-bar`.

### Channel admin (docs.slack.dev, read 2026-12-24, user tokens allowed)

- `bookmarks.add` for folders: `type` `link` or `local_folder`, `parent_id` is the folder's id. A folder has no `link` (`parent_with_link`). Errors also `too_many_tabs` (15), `too_many_bookmarks` (100), `invalid_emoji`, `invalid_link`, `permission_denied`, `restricted_action`.
- `bookmarks.edit`: `channel_id`, `bookmark_id`, `title`, `link`, `emoji` (`""` clears). No `type`, no `parent_id`, so a bookmark cannot move into or out of a folder. A folder takes a title only. Answer `{ok, bookmark}`. Errors also `not_found`.
- `bookmarks.remove`: `channel_id`, `bookmark_id`. Answer `{ok}`. A folder goes with its links; `folder_not_empty` when it holds anything else.
- No method takes a bookmark order.
- `conversations.unarchive`: `channel`. Answer `{ok}`; the caller becomes a member. Errors `not_archived`, `channel_frozen`, `restricted_action`, `not_in_channel`.
- `admin.conversations.convertToPrivate` and `admin.conversations.setConversationPrefs` take only an org admin's app token with an admin scope, not our session.
- `conversations.list`: `types=public_channel,private_channel`, `exclude_archived`. No sort.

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
- Session token: `chat.scheduleMessage` and `chat.scheduledMessages.list` answer `not_allowed_token_type` (live 2026-12-20). The documented trio does not work with xoxc.
- What the web client does (bundle/inf): scheduling is a draft. `drafts.create` with `date_scheduled` (unix s), `is_from_composer=true`, `destinations=[{channel_id[, thread_ts, broadcast]}]`, `blocks` (rich_text), `client_msg_id`, `attachments`, `file_ids` (DM args; CL "schedule_send"; SLK `ScheduleDraft`, request shape inferred and uncaptured). Response `{ok, draft{id, date_created, date_scheduled, destinations, blocks, file_ids, is_sent, is_deleted, last_updated_ts}, files}`. Edit/reschedule `drafts.update {draft_id, client_last_updated_ts, date_scheduled, ...}`, delete `drafts.delete {draft_id, client_last_updated_ts}`, list `drafts.list {is_active:true, limit:25, next_ts}` (cap, SLK; scheduled ones have `date_scheduled != 0`; sent have `is_sent`). Errors: `draft_update_invalid`, `draft_delete_invalid`, `attached_draft_exists`, `draft_has_conflict`.
- Gateway: `draft_create`, `draft_update`, `draft_delete`, `draft_send` (names in DM; fields unconf. SLK: no frames captured).
- Limits in the custom time dialog: 5 minutes to 120 days ahead (CL bundle). The 2023 help says a thread reply cannot be scheduled; the 2026 help omits it; drafts destinations take `thread_ts` (SLK). Unconf.
- Recommend: web path (drafts), the only path left for a session token. Unverified live; decision pending with Casper.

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

## Phase 8: composer, details, notifications

Collected 2026-12-20 from public sources only. No call was made against a real workspace. Same transport and tags as Phase 7. Source keys: `docs`, `SL`, `SLK`, `DM`, `ES`, `WS`, `HELP` as above, plus:
- `CL`: now also `some-du6e/clack` `internal/{core,slack,richtext,ui/composer}/*.go` (`command.go`, `slash_local.go`, `manage.go`, `dnd.go`, `teamprefs.go`, `slack/more.go`, `slack/methods.go`, `ui/composer/blocks.go`) and `docs/{AUTOCOMPLETE-RULES,NOTIFY-RULES,PREFS-AUDIT,EMOJI-PICKER,CHANNELS-AUDIT}.md` (web bundle builds 71420901d111, a84662d2d135, 9f450b8ad3db, 2026-11). Code that says "as Slack sends" is tagged `bundle`; calls its author says he recorded are `cap`.
- `DM` also covers `build/prefs.txt`, `slash-commands.txt`, `message-subtypes.txt`, `rtm-events.txt` (build 140937). `EM`: `iamcal/emoji-data` `emoji.json` (MIT).

### Sending rich text

- Block shape (doc, docs.slack.dev rich-text-block; CL `composer/blocks.go` for what the web client writes): `[{type:"rich_text", block_id, elements[]}]`. Elements: `rich_text_section{elements[]}`, `rich_text_list{style:"bullet"|"ordered", indent (0 base), offset (ordered numbering resumed after a nested list), border (0|1, a list inside a quote), elements[rich_text_section]}`, `rich_text_quote{elements[]}`, `rich_text_preformatted{elements[text only], border:0}`. Newer `rich_text_header` and `rich_text_divider` sit behind the experiment `rich_text_headers_and_dividers` (bundle): do not send.
- Inline elements (bundle, field names differ from the task's shorthand): `text{text, style{bold,italic,strike,code,underline}}`, `link{url, text?, style?}` (text only when it differs from the URL, plus `truncated:true`), `user{user_id}`, `usergroup{usergroup_id}`, `channel{channel_id}`, `broadcast{range:"here"|"channel"|"everyone"}`, `emoji{name, unicode?, skin_tone?}`. Standard emoji: base `name`, `unicode` = lowercase hex code points joined by `-` (toned form included), `skin_tone` 2 to 6 only when `unicode` is absent. Custom emoji: `name` only. `user`, `usergroup`, `channel`, `broadcast` and `emoji` take the same optional `style` without `code` (doc, the element pages under docs.slack.dev block-elements). Styles are omitted when false. A newline is a `\n` inside `text`; a blank line is a text of `\n`.
- Underline: yes. The doc's own rich_text example shows `style.underline`, and the web composer binds Mod+B, I, U (bundle, CL COMPOSER-AUDIT). Headings disable underline unless the experiment above is on. Read-only style flags the client also sets: `highlight`, `client_highlight`, `unlink`: never send.
- What the web client sends (bundle, CL `slack/methods.go` "BlocksOnly"): `chat.postMessage` with `channel`, `blocks`, `client_msg_id` (UUID), and for a reply `thread_ts` plus `reply_broadcast=true`. No `text`, no `link_names`, no `unfurl_links`: the server derives the text from the blocks. DM lists `chat.postMessage: blocks, channel, text, thread_ts` as the client's args. `_x_*` params are optional (see Phase 7). `client_msg_id` comes back on the gateway echo, which is how the pending copy is matched (CL `send.go`).
- GIF picker (web-only, captured from the web client; `gif.search`'s reply is from its bundle): `gif.featured {limit:50}` and `gif.search {query, limit:50}`, no paging. Reply `gifs[]`: `id`, `url`, `content_description`, `media_formats.{tinygif,tinygifpreview,gif,gifpreview,mp4}` with `url`, `dims:[w,h]`, `size`. `tinygif` is a 200 px wide animated WebP on `media*.giphy.com`. The client waits 360 ms after the last key. A workspace can switch the picker off with the pref `allow_native_gif_picker` (bundle), off when absent: `client.extras {extras:["team_prefs"]}` gives `team_prefs.{toplevel_prefs, workspace_prefs.<team id>}`; on Enterprise Grid the client reads the org's from `enterprise.prefs.get` (`locked_prefs`). Read at each sync.
- A picked GIF is sent as one attachment each on `chat.postMessage` (captured), next to `blocks` (`[]` without text): `attachments=[{"blocks":[{"type":"image","image_url":<tinygif url>,"alt_text","image_width","image_height","image_bytes","is_animated":true,"fallback","title":{"type":"plain_text","text":"GIF","emoji":true}}]}]`. The web client adds a random `block_id` and `unfurl=[]`, which the app leaves out.
- Plain-text path (doc): `text` with `<@U..>`, `<#C..>`, `<!here>`, `<!channel>`, `<!everyone>`, `<!subteam^S..>`, `<url|label>`; escape `&`, `<`, `>` as `&amp;`, `&lt;`, `&gt;`. `link_names` no longer links users (doc), so ids are required. Equally valid for delivery and mentions, but lossy: no underline, no real lists, no emoji skin tone element. Limits: 4,000 advised, 40,000 truncated, `msg_too_long` (doc).
- Errors (doc): `channel_not_found`, `not_in_channel`, `is_archived`, `msg_too_long`, `no_text`, `restricted_action`, `restricted_action_read_only_channel`, `restricted_action_non_threadable_channel`, `restricted_action_thread_locked`, `message_limit_exceeded`, `rate_limited`, `ekm_access_denied`, `duplicate_message_not_found`, `duplicate_channel_not_found`.
- Current app send: `Client::post_message` (`crates/slack-api/src/client.rs`) sends `channel`, `text` (escaped by the caller), optional `thread_ts` and `reply_broadcast`. No `blocks`, no `client_msg_id`.
- Recommend: `blocks` (rich_text) plus `client_msg_id`, no `text`, exactly as the web client; keep the current text path only for a message with no formatting if a block build fails.

### Autocomplete data

- People `@`: edge API `POST https://edgeapi.slack.com/cache/<enterprise or team id>/users/search`, JSON body (`text/plain`) `{token, enterprise_token (same), query, count:25, fuzz:1, enable_workspace_ranking:true, include_profile_only_users:true, current_channel, default_workspace}`, response `{results[user]}`; `?_x_app_name=client` (cap, CL `slack/more.go` `SearchUsersWith`, composer args from CL AUTOCOMPLETE-RULES; the omniswitcher variant adds `search_email`, `top_users`, `filter`, captured from app.slack.com 2026-11-08). Local candidates first: the web client matches every member it holds in memory and calls the server only for a non-empty query, aborting the previous call per keystroke, waiting at most 2 s (bundle, CL). `users.list` is never needed. A documented `users.search` does not exist; `search.modules.people` is the people-tab search (CL CHANNELS-AUDIT), not in DM's api list for build 140937. unconf: edge token acceptance for a plain `xoxc` session outside Grid (CL sends `token` twice).
- Recommend: local users already cached from messages and `users.info`, then edge `users/search` for the rest. If the edge call fails, local only.
- Channel members for a channel (also relevant to details): `conversations.members` (doc: `channel`, `cursor`, `limit` default 100, response `members[]`, `response_metadata.next_cursor`; errors `fetch_members_failed`, `invalid_cursor`, `invalid_limit`, `channel_not_found`) answers `enterprise_is_restricted` for session tokens on Grid (CL note, cap-grade). The web client uses edge `users/list` `{channels:[C..], filter:"everyone"|"everyone AND NOT bots AND NOT apps", present_first:true, count, marker}` -> `{results[], next_marker}` (cap, CL `ChannelMembers`). Name clash with the banned `users.list`: it is a different, channel-scoped edge endpoint. Needs Casper's yes.
- User groups `@`: `usergroups.list` (doc, Tier 2; item fields unverified live, the list was empty): `include_count`, `include_disabled`, `include_users`, `team_id` (org tokens only). Response `usergroups[{id "S..", team_id, name, handle, description, is_external, date_create, date_update, date_delete, auto_type ("admin"|"owner"|null), user_count, prefs{channels,groups}}]`. Web client sends `include_count=true`, `include_disabled=false`, loads all once and matches locally; the enterprise host answers an empty list (cap, CL). Mention token `<!subteam^S..>` in text, `usergroup{usergroup_id}` in blocks; the typed form is `@handle`. Own membership: `usergroups.membership` (web-only, no args, `user_is_restricted` for guests = none). Gateway `subteam_created`, `subteam_updated`, `subteam_deleted`, `subteam_members_changed`, `subteam_self_added`, `subteam_self_removed` (DM, fields unconf; refetch on any).
- Channels `#`: local list of known channels first, then edge `channels/search` `{query, count:25, fuzz:1, filter:"xws"}` (cap, CL) or `search.modules.channels` (`query`, `count`, `cursor`, `module`, `channel_type`, `sort`; DM args). Recommend local only (it already holds the sidebar and `conversations.list` results); add `search.modules.channels` later if non-member channels must match.
- Emoji `:`: custom set from `emoji.list` (doc; already used: `Client::emoji_list`, `crates/slack-api/src/client.rs`, `crates/core/src/custom_emoji.rs`), values are an image URL or `alias:<name>`. Standard set: the repo ships the `emojis` crate 0.7 (`crates/core/Cargo.toml`); Slack's names come from `crates/core/data/emoji_names.tsv` (iamcal/emoji-data, `scripts/gen-emoji-names`, read by `crates/core/src/emoji_names.rs`). The crate has `skin_tone()`, `skin_tones()`, `with_skin_tone()`, `shortcodes()` (read from the vendored source, `emojis-0.7.2/src/lib.rs`). The table's source: `EM` `emoji.json`, 1,919 entries, fields `name, unified, short_name, short_names[], sort_order, category, subcategory, added_in, skin_variations{<tone hex "1F3FB".."1F3FF">:{unified,...}}, texts`; 330 entries have `skin_variations`; MIT.
- Skin tones: user pref `preferred_skin_tone` (DM prefs.txt, CL EMOJI-PICKER writes it with `users.prefs.set`); value format unconf (read it once with `users.prefs.get prefs=preferred_skin_tone` before writing). Typed syntax `:wave::skin-tone-3:` where N is 2 (1F3FB) to 6 (1F3FF); `emoji_use` and `frecency` store names without the tone (CL). Only emoji with `skin_variations` take a tone. Frequent emoji: see Quick reactions.
- Recommend: `:` fully local (standard from the crate, custom from `emoji.list`), tone applied from `preferred_skin_tone`, sent as `emoji{name, unicode, skin_tone}`.

### Slash commands

- Run: `chat.command` (web-only, DM lists it; bundle, CL `core/command.go`): `command` (the matched command's `name`, else the typed word lowercased), `disp` (as typed), `channel`, `client_token` (`web-<unix ms>` in SLK's capture; our app sends the same with app actions on, and a UUID v4 while `APP_ACTIONS_AVAILABLE` is off; an app that answers with `views.open` makes Slack push `view_opened {client_token}`, and the modal opens only for a token this client queued), optional `thread_ts`, `team_id` (Grid, single-workspace command), `app_id`. Arguments go as `blocks` (rich_text of the text after the command word), not `text`; blank arguments send neither. Response `{ok, response (mrkdwn string shown to the viewer), keep_input?}`.
- Errors (bundle, CL): `restricted_action` ("not allowed... Talk to your Workspace Owner"), `unknown_command`, `dlp_user_warning`, `restricted_in_threads`, `dispatch_failed` (app did not answer), anything else "failed with the error <code>". A body with `silence_error` shows nothing. A command unknown within the last 30 s in the same channel fails locally without a call.
- Command list: `client.appCommands` (web-only, no args; bundle, CL; DM lists it, build 140937) -> `{commands[{name ("/x"), canonical_name?, desc, usage, type ("core"|"app"|"service"; "client" is added locally), app, app_name, icons{image_32..image_512}, teams[], is_workspace_agnostic}]}`. Live: no `is_runnable_from_thread` (read as true) and no `aliases[]`; an alias is its own entry with `alias_of`, all workspaces' commands, apps included. Fallback `commands.list` (CL; DM no longer lists it): `{commands{<name>:{...same}}}` as a map, leaves out most apps' commands. Command matching: lowercase, deburred, canonical name or alias.
- Replies: the `response` string is shown by the client as a local Slackbot ephemeral ("Only visible to you", type `temp_slash_cmd_feedback`, `threads_temp_slash_cmd_feedback` in a thread), removed when the next command runs (bundle, CL). Ephemerals an app sends later through `response_url` arrive on the gateway as a `message` event with `is_ephemeral:true` (CL `types.go`, `ts` is not persisted; not in history).
- App ephemerals (`/giphy cats`; captured from the web client by `gammons/slk`, `docs/superpowers/specs/2026-10-12-slash-commands-captures/`): a `message` with `is_ephemeral:true` and only a `bot_id` to name its sender (`bots.info` has `name`, `app_id`, `icons`), the content and an `actions` block in `attachments[].blocks`. A press is `blocks.actions`: see "App actions and dialogs". The app then answers over the gateway: Shuffle a `message_changed` with the same inner `ts` (inner `is_ephemeral:true`), Send and Cancel a `message_deleted`.
- Local in the web client (bundle, CL `slash_local.go`: Slack's `getCommands` store list, type `client`): `/archive /collapse /color(/colour) /expand /invite /invite_people /leave(/close,/part) /msg(/dm) /open(/join) /remove(/kick) /rename /search(/s) /shortcuts(/keys) /topic /feedback /gif`. Everything else goes to `chat.command`, including `/me /shrug /tableflip /status /away /dnd /remind /mute /who` (inf: CL has no local handler for them, and DM's list shows `/me` as a message subtype `me_message`).
- Mapping for a client that wants documented calls (doc unless noted):
  - `/me text`: `chat.meMessage {channel, text}` -> `{ok, channel, ts}` (errors `msg_too_long`, `no_text`, `rate_limited`, `is_archived`); result has `subtype:"me_message"`. unconf whether xoxc may call it. Fallback `chat.command`.
  - `/shrug [text]`: post `text + " ¯\_(ツ)_/¯"` through `chat.postMessage` (HELP 201259356: "Append ¯\_(ツ)_/¯ to the end of your message"). Whether the web client does this locally or through `chat.command` is unconf.
  - `/status`, `/away`: `users.profile.set` (see Profiles and status); `users.setPresence {presence:"away"|"auto"}` (doc, `invalid_presence`). HELP 201259356 describes `/status` as "Set your status to away or active", which is `/away`'s job: the help text is loose.
  - `/dnd`: grammar from HELP 214908388: `/dnd for 15 mins`, `/dnd 15 minutes`, `/dnd until 17:00`, `/dnd until 5pm`, `/dnd until tonight`, `/dnd until tomorrow morning`, `/dnd off`. Calls: `dnd.setSnooze {num_minutes}` / `dnd.endSnooze` (doc). The natural-language parse is the server's, so recommend `chat.command` for anything beyond `<n> minutes|hours` and `off`.
  - `/remind [#channel] [what] [when]` (HELP 208423427, e.g. `/remind #marketing-team to submit expenses every Thursday`; repeats by day only; `/remind list`). The product choice here is `saved.add` with `date_due` (Phase 7), which needs the time parsed locally. The server's own `/remind` through `chat.command` makes a classic reminder instead (retired, see Reminders and Later).
  - `/mute [#channel]`: `users.prefs.setNotifications {name:"muted", value, channel_id}` (see Notifications).
  - `/leave`: `conversations.leave`. `/invite @u [#c]`: `conversations.invite {channel, users}`. `/remove @u` or `/kick`: `conversations.kick {channel, user}`. `/rename`: `conversations.rename`. `/topic text`: `conversations.setTopic {channel, topic}` (web client adds `reason:"submitChannelTopic"`; max 250 chars, topic does not format or link). `/archive`: `conversations.archive`.
- Recommend: the command list from `client.appCommands` (fall back to `commands.list`), local handling for the client list above, `chat.command` for everything else, documented calls only where they exist (`/me`, `/leave`, `/invite`, `/topic`).

### Conversation details

- `conversations.info` (doc): `channel`, `include_num_members`, `include_locale`; the web client also sends `display_counts`, `return_app_home`, `timezone_count` (DM). Fields: `id, name, name_normalized, is_channel, is_group, is_im, is_mpim, is_private, is_general, is_archived, is_member, is_shared, is_ext_shared, is_org_shared, is_frozen, is_org_mandatory?, creator, created (unix s), unlinked, topic{value, creator, last_set}, purpose{value, creator, last_set}, num_members, properties{...}`. Errors `channel_not_found`, `team_added_to_org`.
- Members: see Autocomplete data (edge `users/list`; `conversations.members` is documented but Grid-restricted for session tokens).
- `conversations.invite {channel, users (csv, max 1000), force?}` (doc): errors `already_in_channel`, `cant_invite`, `cant_invite_self`, `is_archived`, `user_is_restricted`, `user_not_found`, `no_user`, `not_in_channel`, `invitee_cant_see_channel`, `org_user_not_in_team`, `ura_max_channels`, `no_external_invite_permission`, `app_cannot_join_channel`, `external_channel_migrating`, `method_not_supported_for_channel_type`.
- `conversations.kick {channel, user}` (doc): `cant_kick_self`, `cant_kick_from_general`, `not_in_channel`, `restricted_action`, `user_not_found`, `no_user`, `leave_failed`, `not_supported`.
- `conversations.rename {channel, name}` (doc; web adds `validate=true`, `skip_rename_message`): response `channel`; errors `name_taken`, `invalid_name`, `invalid_name_maxlength`, `invalid_name_punctuation`, `invalid_name_required`, `invalid_name_specials`, `not_authorized` (only the creator, a workspace admin or a Channel Manager), `is_archived`, `not_in_channel`. Name rule: lowercase letters, digits, `-`, `_`, max 80 (the server normalises: store the returned `name`).
- `conversations.setTopic {channel, topic}` and `conversations.setPurpose {channel, purpose}` (doc): caller must be a member; errors `too_long`, `user_is_restricted`, `is_archived`, `not_in_channel`, `method_not_supported_for_channel_type`. Setting posts a `channel_topic` or `channel_purpose` system message.
- `conversations.archive {channel}` (doc): `already_archived`, `cant_archive_general`, `cant_archive_required` (org-mandatory), `restricted_action`, `not_in_channel`. `conversations.unarchive`: see "Channel admin". `conversations.leave {channel}` (doc): `cant_leave_general`, `cant_leave_permission_denied`, `last_member`, `is_archived`; a non-member gets `ok:false, not_in_channel:true`.
- Who may do what: the old `who_can_*` team prefs are not in DM's pref list for build 140937 (`team:` prefs hold `who_can_change_team_profile`, `who_can_manage_integrations`, `invites_only_admins`, `default_channel_creation_enabled`, `warn_before_at_channel`, `loud_channel_mentions_limit`; none for archive, kick or rename), so the web client asks the server: `permissions.info {user_id, permissions: JSON ["RENAME_CHANNEL","ARCHIVE_CHANNEL",...], channel_id (omitted for IMs)}` -> `{allowed[]}` (cap-grade, CL `core/chdetails.go`). Names seen: `RENAME_CHANNEL`, `ARCHIVE_CHANNEL`, `UNARCHIVE_CHANNEL`, `DELETE_CHANNEL`, `MANAGE_CHANNEL_PERMISSIONS`, `MANAGE_CHANNEL_POSTING_PERMISSIONS`, `MANAGE_CHANNEL_TABS`, `CONVERT_PRIVATE_TO_PUBLIC`, `CREATE_PUBLIC_CHANNEL`, `CREATE_PRIVATE_CHANNEL`. A kick permission name is unconf. Local rules the client also applies: no archive for DMs, `#general`, org-mandatory, archived or not-member (admin excepted). Team prefs: `team.prefs.get` (web-only, `target_team`) -> `{prefs{}}`, gateway `team_pref_change {name, value, team_id}`; the user's `is_admin`, `is_owner` are on `users.info` / `client.userBoot` self.
- Integrations and apps in a channel: no `conversations.listIntegrations` is known. The web client lists them as the channel's members of kind app: edge `users/list {channels:[C..], filter:"apps", index:"users_by_realname", count, marker}` (cap, CL `ChannelApps`, tab "Agents & apps"; "Integrations" when the experiment `channel_details_agents_apps_tab` is off). Details: `bots.info {bot}` (doc; `bots_not_found` for org apps on the enterprise host), `apps.profile.get`, `apps.channelGrants.v2.list {channel_id, cursor}` and `.remove {bot_user_id, channel_id}` (DM args, unconf shape). Adding an app: `apps.index.list|search` and an app-user invite; out of scope.
- Gateway: `channel_rename`, `channel_archive`, `channel_unarchive`, `channel_left`, `member_joined_channel`, `member_left_channel` (DM), plus `message` with subtype `channel_topic`/`channel_purpose` (doc). Topic and purpose change fires no dedicated event in DM's list: read them from the system message or refetch `conversations.info`.

### Notifications and DND

- `dnd.info {user?}` (doc, Tier 3) -> `{dnd_enabled, next_dnd_start_ts, next_dnd_end_ts, snooze_enabled, snooze_endtime, snooze_remaining (s), snooze_is_indefinite}`; snooze fields only for the caller and `snooze_endtime`/`remaining` only when enabled. Web adds `dnd_profile_status{type:"scheduled_dnd"|other, text, emoji}` (cap-grade, CL). `dnd.setSnooze {num_minutes}` -> the snooze fields; `dnd.endSnooze` -> status; `dnd.endDnd` ends the scheduled session (`not_in_dnd`); `dnd.teamInfo {users csv, max 30}` for others (web-only, CL). Doc marks these `enterprise_is_restricted` on Enterprise tokens: unconf for the Grid session. Active = snooze on and (`snooze_endtime` is 0 or later than now), or `dnd_enabled` and `next_dnd_start_ts <= now < next_dnd_end_ts` (CL).
- Schedule prefs (DM prefs.txt, CL PREFS-AUDIT): `dnd_enabled` (bool), `dnd_start_hour`, `dnd_end_hour` ("H:MM", sometimes unpadded; the pair is the working-hours window, `dnd_end_hour` is when notifications start), `dnd_days` (`everyday`|`weekdays`|`custom`, values inf), and per day (`monday`..`sunday`) `dnd_enabled_<day>` (`all_day`|`partial`|`disabled`), `dnd_before_<day>`, `dnd_after_<day>` (CL: "None" = all_day). Written with `users.prefs.set prefs=<JSON>` (the multi form, only changed prefs plus `dnd_enabled:true`) or `name`/`value` (cap-grade, bundle). Also `mega_dnd_expiration`, `priority_dnd_override`, `scheduled_dnd_status`, `focus_mode_status`.
- Global notification prefs: pref `all_notifications_prefs`, a JSON string `{global:{global_desktop, global_mobile, global_mpdm_desktop, global_keywords (csv), global_desktop_push_enabled, no_text_in_notifications, ...}, channels:{<id>:{desktop, mobile, muted, follow_all_threads, suppress_at_channel, badge_all_unreads, desktop_push_enabled, temp_mute_expiration_ts}}}` (bundle, CL `store.go`; values may be strings "true"/"false" or numbers). Levels: `everything` ("All new messages"), `mentions_dms` ("Direct messages, mentions and keywords"), `nothing`; `nothing` reads as `mentions_dms` for the desktop level and a group DM uses `global_mpdm_desktop` (CL NOTIFY-RULES). Other user prefs: `mute_sounds`, `desktop_sound`, `huddle_invite_sound_v2`, `mute_huddle_sounds`, `push_idle_wait`, `threads_everything`, `reminder_notification_time`, `vip_users` (csv). Legacy `muted_channels` (csv) is still read and merged with `channels.<id>.muted`; `highlight_words` is superseded by `global_keywords`. Read: `users.prefs.get` (all, or `prefs=csv`). The app reads `threads_everything` explicitly false as "replies in followed threads do not notify, mentions still do"; this meaning is assumed, not checked on a real account.
- Write: `users.prefs.setNotifications` (web-only; DM args `channel_id, channel_ids, global, name, prefs, sync, value`; bundle, CL `manage.go`, `prefs_more.go`):
  - one channel: `name`, `value` (text, "true"/"false"), `channel_id`, `global=false`, `sync=false`. Several: `prefs=[{"name","value","sync"?}]`, `channel_ids`, `global=false`, `sync`.
  - global: `name`, `value`, `global=true`, `sync=false`; several: `prefs=[...]`, `global=true`.
  - Channel names: `desktop`, `mobile` (`everything|mentions_dms|nothing`), `muted`, `temp_mute_expiration_ts` (unix s, "Temporarily mute"), `follow_all_threads`, `suppress_at_channel`, `badge_all_unreads`, `desktop_push_enabled`. With `sync=true` mobile follows desktop and an explicit `mobile` fails `cannot_sync` (cap, CL "verified"): send desktop with `sync=true` when mobile is equal or unset, otherwise unsynced.
  - Mute is the same call with `name=muted`.
- Gateway: `pref_change {name, value}` (user prefs; `all_notifications_prefs` arrives whole, as the JSON string), `team_pref_change {name, value, team_id}`, `dnd_updated {user, dnd_status{dnd_enabled, next_dnd_start_ts, next_dnd_end_ts, snooze_enabled, snooze_endtime}}` (own), `dnd_updated_user` (others), `dnd_override`, `dnd_invalidated` (names in DM; the first two shapes cap-grade CL, rest unconf: refetch `dnd.info`). No `channel_muted` event exists in DM's list: mute rides `pref_change`.
- Recommend: read `all_notifications_prefs` (plus `muted_channels`) from `users.prefs.get` at boot and on every `pref_change`; write per-channel and global levels, mute and temp mute with `users.prefs.setNotifications` as above, never `users.prefs.set` for them, so Slack's other clients follow. Re-read prefs after a write instead of patching locally. DND: `dnd.info` at boot and on `dnd_updated`, `dnd.setSnooze`/`dnd.endSnooze` for the pause menu, schedule through `users.prefs.set`.

### Web-only methods phase 8 would use

- `chat.command`: run a slash command (blocks args, `client_token`).
- `client.appCommands`: the slash command list for `/` autocomplete (`commands.list` is the fallback).
- Edge `users/search`: `@` autocomplete beyond the local cache (`edgeapi.slack.com/cache/<id>/`).
- Edge `users/list` (channel-scoped): channel members and the apps list. Not `users.list`.
- `users.prefs.get` and `users.prefs.set`: already web-only in use; add `preferred_skin_tone` and the DND schedule prefs.
- `users.prefs.setNotifications`: per-channel and global notification levels, mute, temp mute, keywords.
- `permissions.info`: which channel actions the viewer may do (rename, archive, delete).
- `team.prefs.get`: workspace prefs (optional, for warn-before-@channel).
- `usergroups.membership`: own groups (optional).
- Possibly `dnd.teamInfo` and `search.modules.channels`, only if a feature needs them.

## App actions and dialogs

Collected 2026-12-23 from public sources only, for GitHub issue #103. Nothing here was sent from this project. It covers what Slack's own web client sends and receives when a user uses a control in an app message or an app dialog. Same transport as above: a form body with `token`, plus the `d` cookie; JSON parameters are strings inside the form. The web client also sends `_x_reason`, `_x_mode=online`, `_x_sonic=true`, `_x_app_name=client` (tracking, optional).

Status of each fact:
- `verified`: a real capture of the web client in a public source, or our own live run.
- `documented`: docs.slack.dev. It describes what the app gets, not what the client sends, unless said otherwise.
- `assumed`: another client's code or notes, or inferred. This includes clients that say they copy Slack's JS bundle ("bundle"), and another client's live run ("run live"): Slack accepted it, but it is not proof of what the web client sends.

Source keys. `SLK`, `SLKM`, `SUC`, `ES`, `SL` and `IZ` are pinned in [drafts-and-actions.md](drafts-and-actions.md). Added here:

| Key | Source | Kind |
|---|---|---|
| PA | [oscarbc96/parla, interactivity.md](https://github.com/oscarbc96/parla/blob/3a29b9cc027c7f75db00f7f7102882a422de59de/docs/providers/slack/web-client/interactivity.md), and the `interactive-blocks` fixtures under `crates/providers/slack/` | scrubbed web client captures, 2026-12-15 |
| SLKA | gammons/slk: [ephemeral messages design](https://github.com/gammons/slk/blob/8ff8ee25eba898e578835b3fd22f583dd255ab4e/docs/superpowers/specs/2026-10-09-interactive-ephemeral-messages-design.md) (quotes a captured payload), [attachment_action.go](https://github.com/gammons/slk/blob/8ff8ee25eba898e578835b3fd22f583dd255ab4e/internal/slack/attachment_action.go) (code) | capture of the payload only |
| IZM | izie-datamine: [block actions and modals](https://github.com/IzieStratt/izie-datamine/blob/772d733ba3f4452d7b35a6e01465f7f54b0c021f/website/public/__subdomains/vs/redocumented/docs/methods/block-actions-and-modals-2026-09.md) (own client, run live on Enterprise Grid), [gateway events](https://github.com/IzieStratt/izie-datamine/blob/772d733ba3f4452d7b35a6e01465f7f54b0c021f/website/public/__subdomains/vs/redocumented/docs/methods/gateway-events-2026-10.md) (bundle) | assumed |
| SP | 3kh0/super-platinum: [block_actions.rs](https://github.com/3kh0/super-platinum/blob/58e74550f1e0e4c60e32bb318e8add4e527a307b/crates/super-platinum-core/src/slack/api/block_actions.rs), [block_suggestions.rs](https://github.com/3kh0/super-platinum/blob/58e74550f1e0e4c60e32bb318e8add4e527a307b/crates/super-platinum-core/src/slack/api/block_suggestions.rs), [block_views.rs](https://github.com/3kh0/super-platinum/blob/58e74550f1e0e4c60e32bb318e8add4e527a307b/crates/super-platinum-core/src/slack/api/block_views.rs) | code, bundle |
| CL | some-du6e/clack: [interactive.go](https://github.com/some-du6e/clack/blob/3fdb0090c69e1de7f10e85f879f6e72342959f03/internal/core/interactive.go), [state.go](https://github.com/some-du6e/clack/blob/3fdb0090c69e1de7f10e85f879f6e72342959f03/internal/ui/blockkit/state.go) | code, bundle |
| LO | 0xdeafcafe/loafer: [slack-webapp-methods.md](https://github.com/0xdeafcafe/loafer/blob/9af0863e8fc88160f513c4470bcacfc70d8bcac2/docs/slack-webapp-methods.md) | bundle excerpts. Its guesses are marked and not used here |
| SK | ItsFelix5/slock: [view-modals](https://github.com/ItsFelix5/slock/blob/ee37e78b1b2114faf5250a4b7417f3af0b017f12/packages/plugins/src/view-modals/client/index.tsx) | code |
| SD | IzieStratt/sdmp: [cross-platform.json](https://github.com/IzieStratt/sdmp/blob/28e0d7ea1b9943401594b1a1ad7177c34053c835/build/cross-platform.json); 3kh0/slack-datamine: [rtm-events.txt](https://github.com/3kh0/slack-datamine/blob/b78fb0e9ae1ef7d954d1fbb477009d2f123ba32c/build/rtm-events.txt) | names found in the bundle |
| DOC | docs.slack.dev: block elements, composition objects, views, interaction payloads, legacy messaging, legacy dialogs | documented |

Methods the web client has (SD, names only): `blocks.actions`, `blocks.suggestions`, `chat.attachmentAction`, `chat.attachmentSuggestion`, `views.get`, `views.submit`, `views.close`, `dialog.get`, `dialog.submit`, `dialog.selectSuggestion`, `dialog.notifyCancel`. `views.open`, `views.push`, `views.update` and `views.publish` are called by apps, never by the client (documented).

### blocks.actions

Sent when a control in a message or a dialog is used.

| Field | Value | Status |
|---|---|---|
| `service_id` | the message's or view's `bot_id` | verified (SLK, SLKM, PA) |
| `app_id` | the message's or view's `app_id`. PA's press has none, so it is optional | verified |
| `service_team_id` | the team of the app's bot: `bot_profile.team_id` in a message | verified (PA) |
| | in a view: `app_installed_team_id` | assumed (SL, SP) |
| `actions` | JSON array with one action, below | verified |
| `container` | JSON, below | verified |
| `client_token` | `web-<unix ms>`, new for every press. The server echoes what it gets | verified; the echo of other forms is assumed (IZM, run live) |
| `state` | JSON `{"values":{...}}`, below. `{"values":{}}` for a lone button | verified for the empty form |
| `function_execution_id` | the message's own, when it has one (workflow steps) | assumed (SP, CL, LO) |
| `_x_reason` | `dispatch_action_to_developer` | verified |

Service ids without a bot (assumed, ES): `B01` when the message has none, `BSLACKBOT` for block ids that start with `ai_agent_action:`.

Reply: `{"ok":true}` (verified). What the app does arrives over the gateway: `message_changed`, `message_deleted`, a new message (verified, SLK), `view_opened` or `view_updated` (verified, SLKM, PA).

Container:

| Where the control is | `container` | Status |
|---|---|---|
| the message's own blocks | `{"type":"message","message_ts","channel_id","is_ephemeral":false}` | assumed (ES, SUC, SP, CL; IZM, run live with a button). **No web client capture found** |
| blocks in an attachment | `{"type":"message_attachment","message_ts","attachment_id":1,"channel_id","is_ephemeral"}`, `attachment_id` a number | verified: ephemeral (SLK) and ordinary (PA) |
| a dialog | `{"type":"view","view_id"}` | verified (SLKM) |

- `is_ephemeral` is required: without it `invalid_arguments` (assumed, IZM, run live).
- Replies in a thread, `thread_ts` in the container: SLK's press on an ephemeral **attachment** in a thread has none (verified). For a `message` container the sources differ: SP and CL add it only for an ephemeral in a thread, IZM added it for ordinary replies and Slack accepted that (all assumed).

Errors (assumed): `team_is_restricted` (workspace token on Grid), `invalid_container` (not in the channel), `post_error` with a `message` when the app does not acknowledge within 3 seconds (IZM, run live). CL also lists `dispatch_failed`, `curl_error`, `bot_does_not_own_message`, `action_disabled`, `no_app`, `invalid_service_id`, `user_auth_required`, `connected_team_denied`, `org_install_no_permission`.

#### The action, per element

Every action has `type`, `block_id`, `action_id`. A captured button (verified, SLK, SLKM, PA) adds `text`, and `value`, `style`, `third_party_auth` when the element has them, all as received. The captures have no `action_ts`; SUC adds one.

**No capture of any other element was found.** The rows below are assumed from code (SP, CL). The selection keys match what apps receive (documented). "Copied" fields go along only when the element has them.

| `type` | Selection field | Copied | Cleared |
|---|---|---|---|
| `button` | none | `text`, `value`, `style` | not possible |
| `static_select`, `external_select` | `selected_option`: the option object as received | `initial_option`, `placeholder` | `null` |
| `users_select` | `selected_user`: `"U..."` | `initial_user` | `null` |
| `conversations_select` | `selected_conversation`: `"C..."` | `initial_conversation`, `response_url_enabled` | `null` |
| `channels_select` | `selected_channel`: `"C..."` | `initial_channel`, `response_url_enabled` | `null` |
| `multi_static_select`, `multi_external_select` | `selected_options`: array of options | `initial_options`, `placeholder` | `[]` |
| `multi_users_select` | `selected_users`: array of ids | `initial_users` | `[]` |
| `multi_conversations_select` | `selected_conversations`: array of ids | `initial_conversations` | `[]` |
| `multi_channels_select` | `selected_channels`: array of ids | `initial_channels` | `[]` |
| `overflow` | `selected_option`: `{text, value}` only | none | not possible |
| `datepicker` | `selected_date`: `"YYYY-MM-DD"` | `initial_date` | `null` |
| `timepicker` | `selected_time`: `"HH:mm"` | `initial_time`, `timezone` | `null` |
| `datetimepicker` | `selected_date_time`: unix seconds, a number | `initial_date_time` | `null` |
| `checkboxes` | `selected_options`: array of all ticked options | none | `[]` |
| `radio_buttons` | `selected_option` | `initial_option` | not possible |
| text inputs | `value`: string, trimmed | `initial_value` | `null` |
| `rich_text_input` | `rich_text_value`: a `rich_text` block | not found | not found |

Example, an option picked in a select (assumed):

```json
[{"type":"static_select","block_id":"b1","action_id":"a1","selected_option":{"text":{"type":"plain_text","text":"High"},"value":"high"}}]
```

A cleared single select sending `null` is documented for the app's payload only.

#### state.values

`{"values":{"<block_id>":{"<action_id>":{"type":"static_select","selected_option":{...}}}}}`: per element its `type` and the selection field from the table above, without the copied fields.

- Verified in `views.submit` (SLKM, PA): `plain_text_input` `{type, value}`, `static_select` `{type, selected_option:{text, value}}`, `datepicker` `{type, selected_date}`. The option is echoed exactly as received: PA's option `text` is a `rich_text` block, so do not rebuild it from a string.
- Buttons and overflow menus are never in it (assumed, SP).
- `email_text_input`, `url_text_input`, `number_input`: `value` as a string, a number written plainly (assumed, CL). `file_input`: `files`, an array (assumed, CL).
- What a press in a message sends is unclear (assumed). SP: every stateful element of the message with its current value, the new choice and untouched initial values included. CL: only those with a value, plus checkboxes always. SUC: only the control used. Documented: the app gets the state of all stateful elements. Follow SP.
- CL leaves out the whole `state` field when it is empty. The captures send `{"values":{}}`.

#### When it is sent

- Documented: a select, overflow or radio when an item is chosen; checkboxes on every tick and untick; a multi select on every item; a date picker when a date is chosen and the picker closes; a text input as `dispatch_action_config.trigger_actions_on` says (`on_enter_pressed`, `on_character_entered`).
- A control inside an `input` block sends nothing unless the block has `dispatch_action: true` (documented). Its value goes with `views.submit`.
- `confirm` is shown by the client first and the call waits for the answer (documented). SP also copies `confirm` into the action (assumed).
- A `url` button opens the link. Documented: the app still gets an interaction. ES only opens the link. No capture found.

### blocks.suggestions

Fetches the options of `external_select` and `multi_external_select`. **No web client capture found**, all fields are assumed (SP, CL, SK, LO agree).

- Request: `service_id`, `app_id`, `service_team_id`, `function_execution_id` (optional), `container` (as above), `block_id`, `action_id`, `value` (the typed text). No `client_token`.
- Response: `{ok, options:[{text, value}]}` or `{ok, option_groups:[{label, options}]}`. Documented for the app's answer: 100 options at most.
- `min_query_length`: typed characters needed before a request, default 3 (documented).

### Legacy attachments

Attachments with `actions[]` and a `callback_id` instead of blocks.

`chat.attachmentAction`:

| Field | Value | Status |
|---|---|---|
| `payload` | JSON, below | verified for a button (SLKA) |
| `service_id` | the message's `bot_id`; `B01` when there is none | assumed (ES, SLKA code) |
| `bot_user_id` | sent when known. SLKA code says Slack needs this or `service_id` | assumed (CL, SK) |
| `client_token` | as in `blocks.actions` | assumed (CL, SK) |
| `app_id` | when known | assumed (CL) |

```json
{"actions":[{"id":"2","name":"ignore","text":"Dismiss","type":"button","value":"ignore","style":""}],
 "attachment_id":"1","callback_id":"...","channel_id":"C...","is_ephemeral":true,"message_ts":"...","prompt_app_install":false}
```

- This captured payload is a Slackbot ephemeral. The action is the received one, unchanged, `style` too when empty. `attachment_id` is a **string** here and a number in `blocks.actions` (CL's code sends a number here too).
- CL adds `team_id`, and `thread_ts` in a thread (assumed).
- Select (assumed, ES): `id`, `name`, `text`, `type:"select"`, `style`, `data_source`, `min_query_length`, `selected_options:[{"value":"..."}]`. The app gets the same `selected_options` form (documented). No capture found.
- Reply: only `ok` is used by the sources. The result comes over the gateway, `message_deleted` in the capture (verified).

`chat.attachmentSuggestion`, for `data_source: "external"` (assumed, ES and SL code; no capture found): `service_id`, and `payload` with `name`, `value` (the typed text), `attachment_id`, `callback_id`, `is_ephemeral`, `message_ts`, `channel_id`. Response `{ok, options:[{text, value}]}`; `option_groups` probably too.

Element fields (documented):
- `name`, `text`, `type` (`button` or `select`), `value` (2000 characters), `style` (`default`, `primary`, `danger`). At most 5 actions per attachment.
- `confirm`: `title`, `text`, `ok_text` (default "Okay"), `dismiss_text` (default "Cancel").
- `options[{text, value, description}]` (100 at most) or `option_groups[{text, options}]`. `selected_options`: the first is preselected.
- `data_source`: `static` (default), `users`, `channels`, `conversations`, `external`. `min_query_length` for `external`, default **1**, not 3.

### Views (app dialogs)

#### Calls

| Method | Request | Status |
|---|---|---|
| `views.get` | `view_id`, `_x_reason=fetchView` | verified (SLKM, PA) |
| `views.submit` | `client_token`, `view_id`, `state`, `_x_reason=submit-view`. No `hash` | verified (SLKM, PA) |
| `views.close` | `client_token`, `view_id`, and `root_view_id` to close the whole stack | assumed (SP, CL, SK). No capture found |

- The web client calls `views.get` after every open, update and push, although the event carries the view (verified). Response `{ok, view}`.
- `views.submit` without inputs sends `{"values":{}}` (verified).
- `views.close`: Cancel closes one view; the x, and any close of a view with `clear_on_close`, sends `root_view_id` (assumed). The app hears of it only with `notify_on_close` (documented).

`views.submit` responses:

| The app answers | Response | Status |
|---|---|---|
| push | `{"ok":true,"response_action":"push","view":{...}}`: new `id`, `previous_view_id` is the submitted view, same `root_view_id` | verified (SLKM) |
| clear | `{"ok":true,"response_action":"clear","view":null}`: close everything | verified (SLKM, PA) |
| update | `{"ok":true,"response_action":"update","view":{...}}` | assumed (SP, CL) |
| nothing (empty 200) | no `response_action`: close this view, show the one below | assumed for the reply, documented for the behaviour |
| errors | `{"ok":false,"error":"validation_failed","errors":{"<block_id>":"message"}}`, perhaps `view_error` | assumed (SP, CL) |

- **The sources differ on errors.** Apps answer `response_action:"errors"` with `errors` keyed by `block_id` (documented). SP rejects that value in the client's reply and expects `validation_failed`. Read `errors` whatever `ok`, `error` and `response_action` say.
- `toast_message` may come along (assumed, SP, CL, SK).
- **The app does not answer a submit: no source shows the reply.** CL expects `post_error`, `dispatch_failed`, `curl_error` or `timeout`, and shows "We had some trouble connecting. Try again?". The app has 3 seconds (documented). Keep the dialog and its input on any unknown error.

#### Gateway events

| Event | Fields | Status |
|---|---|---|
| `view_opened` | `view_id`, `root_view_id`, `previous_view_id`, `client_token`, `timeout_range` (10000, ms), `view_type` (`modal`), `title`, `submit`, `close`, `app_id`, `app_installed_team_id`, `channel_id`, `view`, `event_ts` | verified (SLK, PA) |
| `view_updated` | `view_id`, `app_id`, `app_installed_team_id`, `view`, `event_ts`. No `client_token`, no `view_type` | verified (SLKM) |
| `view_pushed`, `view_closed` | **do not exist** in SD's event list. `view_closed` is only a payload to the app (documented) | assumed |

- PA has `null` for `app_id` and `app_installed_team_id` in `view_opened`, with `app_id` set in `view`: read the view first.
- IZM got `view_opened` with the view's fields flat and no `view` (another socket, run live). Accept both; `views.get` fills what is missing.
- slk's gateway code also handles `view: null` in `view_updated`: fetch it (assumed).
- A view pushed by the app itself (`views.push`) should arrive as `view_opened` with `previous_view_id` set (assumed, IZM, LO; not captured).
- Client token rule (assumed, bundle: IZM, SP, CL, LO): show a dialog only when its `client_token` is one this client sent, less than `timeout_range` ago. Every client of the user gets the event, so without the rule a dialog also opens here for a press made elsewhere. Tokens come from `chat.command`, `blocks.actions` and `chat.attachmentAction`.

#### View object

Verified (SLKM, PA): `id`, `team_id`, `type`, `blocks`, `private_metadata`, `callback_id`, `state{values}`, `hash`, `title`, `submit`, `close`, `clear_on_close`, `notify_on_close`, `previous_view_id`, `root_view_id`, `app_id`, `external_id`, `app_installed_team_id`, `bot_id`. Documented and optional: `submit_disabled`.

Limits and rules (documented):
- `title`, `submit`, `close`: 24 characters, plain text. `private_metadata` 3000, `callback_id` 255, 100 blocks.
- `submit` is required when there is an `input` block. Three views in a stack (`push_limit_reached`).
- `hash` is only for the app's own `views.update` (`hash_conflict`).
- An update keeps what the user typed when `block_id` and `action_id` stay the same.

#### Inputs and limits

Documented:
- `input` block: `label` and `hint` 2000 characters, `optional` default false, `dispatch_action` default false. `block_id` and `action_id` 255. `actions` block: 25 elements.
- `plain_text_input`: `min_length` 0 to 3000, `max_length` 1 to 3000, `multiline`. `email_text_input`, `url_text_input`: no limits of their own.
- `number_input`: `is_decimal_allowed` (required), `min_value`, `max_value`, both strings.
- `file_input`: `max_files` 1 to 10, default 10; `filetypes`, all when missing.
- Selects: 100 options or 100 option groups; `max_selected_items` on multi selects, 1 or more. Overflow 5 options, checkboxes and radio buttons 10.
- Option: `text` 75, `value` 150, `description` 75, `url` 3000 (overflow only). `placeholder` 150. Button: `text` 75, `value` 2000, `url` 3000.
- `conversations_select`: `default_to_current_conversation`; `filter` with `include` (`im`, `mpim`, `private`, `public`), `exclude_external_shared_channels`, `exclude_bot_users`.
- `confirm`: `title` 100, `text` 300, `confirm` 30, `deny` 30, `style` `primary` or `danger`.

The client checks these before it submits. Texts (assumed, CL): "Please complete this required field.", "Please enter at least N characters.", "Please enter a valid email address.", "Please enter a valid URL.", "Please enter a valid number.", "Please enter a number greater than or equal to N."

### Old dialog.*

The dialogs from before views, documented as outmoded. All client calls are assumed (ES, CL, SL code; no capture found).

- Gateway `dialog_opened`: `dialog_id`, `client_token`, `timeout_range`, `app_id`, `dialog_title`, `dialog_submit_label`. Same token rule.
- `dialog.get {dialog_id}` returns `dialog{title, submit_label, callback_id, state, notify_on_cancel, elements[]}`. `dialog.submit {dialog_id, submission}`, `submission` a JSON map of element name to value. Field errors are `dialog_errors[{name, error}]` in CL and `errors` in SL. `dialog.selectSuggestion {dialog_id, name, value}`, `dialog.notifyCancel {dialog_id}`.
- Elements (documented): `text`, `textarea`, `select`, 10 at most.

Recommend: skip, out of scope. A press that opens one shows nothing here.

### Assumed, needs a live check

Each needs an app we own in a test workspace, or a capture of the web client's own request there.

| Id | Assumption | What would prove it |
|---|---|---|
| L1 | A control in a message's own blocks uses the `message` container | Press a button there: `ok:true` and the app gets it |
| L2 | A thread reply works without `thread_ts` in the container | The same press on a reply, first without `thread_ts` |
| L3 | The action shapes for selects, multi selects, overflow, pickers, checkboxes, radio buttons | Use one of each: the app's payload has the choice |
| L4 | `state` holds every stateful element of the message | Two selects in one message, set both: capture the web client's second request |
| L5 | Clearing sends `null` for a single choice and `[]` for a list | Clear a select and untick the last checkbox: the app's payload |
| L6 | `blocks.suggestions` request and response | Type in an external select: options come back, with and without groups |
| L7 | Legacy select action, and the form fields next to `payload` | Pick in a legacy menu: the app gets `selected_options` |
| L8 | `chat.attachmentSuggestion` | Type in a legacy external menu: options come back |
| L9 | Field errors come as `validation_failed` with `errors` | Submit to an app that answers `response_action:"errors"`: the reply |
| L10 | `update` returns the new `view` in the reply | Submit to an app that answers `update`: the reply |
| L11 | `views.close` fields, and `root_view_id` for the stack | Close one of two views, then all, with `notify_on_close`: the app gets `view_closed`, `is_cleared` right |
| L12 | An app's `views.push` arrives as `view_opened` with `previous_view_id` | A button in a dialog whose app calls `views.push`: the event |
| L13 | The error when the app does not answer a submit | Submit to an app that waits 5 seconds: the reply |
| L14 | `app_id` can be left out for any app, as PA did for a workflow bot | The L1 press without `app_id` |
| L15 | Our gateway sends `view_opened` with a nested `view` | Any press that opens a dialog: the event |
| L16 | A press in a dialog sends the typed inputs in `state` | Type, then press a button in the dialog: the app's `view.state` has the text |
| L17 | A `url` button also sends `blocks.actions` | Click one in the web client: a request goes out or not |

## Confirmed live (2026-12-20)

Recorded with slack-live against one real workspace (non-enterprise), session token, redacted to names and types. Reads in channels and the self DM, writes in the self DM only. Field names and types only.

### Reads

- `auth.test`: `user_id`, `team_id`, `team`, `url`, `user` (strings), `is_enterprise_install` (bool).
- `client.userBoot`: team object (`id`, `name`, `domain`, `url`, `icon` of strings and one bool). Channel objects: `id`, `name`, `is_mpim`, `is_private`, `is_archived`, `is_open`, `is_general` (bool), `members[]`, `user`, `properties.is_dormant` (bool); no `is_member` on most, no `latest` or `last_read`. Group DMs sit in the channels array (`is_mpim` true). IMs carry `user` and `is_open`. Top-level key names were hidden by the redaction: unverified.
- `client.counts`: three arrays of `{id, has_unreads, mention_count, latest, last_read, history_invalid, updated}` and a `threads{has_unreads, mention_count, ...}` object. No activity count. Top-level names matched by shape only.
- `client.appCommands`: `commands[]` with `name`, `name_normalized`, `canonical_name`, `alias_of`, `alias_of_normalized`, `desc`, `usage`, `type`, `app`, `app_name`, `service_name` (strings), `icons` (object of strings), `is_workspace_agnostic` (bool), `teams[]` (strings); top level also `app_actions[]` and `cache_ts`. No `is_runnable_from_thread`, no `aliases[]`.
- `conversations.history`: `messages[]` with `ts`, `type`, `text`, `user`, `team`, `bot_id`, `client_msg_id`, `subtype`, `thread_ts`, `latest_reply` (strings), `reply_count`, `reply_users_count` (numbers), `reply_users[]`, `edited{ts, user}`, `reactions[{name, count, users[]}]`, `blocks[]`, `metadata` (on bot messages), `subscribed`, `is_locked` (bools). Top level `has_more`, `is_limited` (bool, history capped by the plan), `pin_count`, `channel_actions_count` (numbers), `channel_actions_ts` (null), `response_metadata.next_cursor`. Bot messages carry `user` (the bot user) and `bot_id`, no `username`.
- `conversations.replies`: the same message fields plus `parent_user_id` on replies; `has_more`, `response_metadata.next_cursor`.
- `conversations.info`: `id`, `name`, `is_private`, `is_general`, `is_archived`, `is_member`, `is_im`, `is_mpim`, `creator`, `created`, `topic{value, creator, last_set}`, `purpose{value, creator, last_set}`, `num_members`. No `is_org_mandatory`.
- `conversations.list`: `id`, `name`, `is_private`, `is_general`, `is_archived`, `is_member`, `num_members`, `topic.value`, `purpose.value`, `created`; `response_metadata.next_cursor` (string).
- `conversations.members`: `members[]` (strings), `response_metadata.next_cursor`.
- `emoji.list`: `emoji` (map of name to URL or `alias:` string), `cache_ts`.
- `search.messages`: `matches[]{ts, text, user, username, permalink, channel{id, name, is_im, is_mpim, ...}}` (a DM's `channel.name` is the peer's id), `paging` (4 numbers), `pagination` (6 numbers), `total`.
- `saved.list`: `saved_items[]{item_id, item_type, ts, date_created, date_due, date_completed, date_snoozed_until, date_updated, is_archived, state, todo_state}`, `counts` (keys hidden), `response_metadata.next_cursor`.
- `dnd.info`: `dnd_enabled`, `next_dnd_start_ts`, `next_dnd_end_ts`, `snooze_enabled`; `snooze_endtime` absent when not snoozed.
- `users.info`: `id`, `name`, `real_name`, `deleted`, `is_bot`, `is_admin`, `is_owner`, `tz`, `tz_offset` (number), `profile` (keys hidden; userBoot `self` shows `title`, `display_name`, `real_name`, `status_text`, `status_emoji`, `status_expiration` as a number).
- `users.prefs.get`: `prefs` object of strings and bools. `muted_channels` and `all_notifications_prefs` are strings; keys and contents otherwise hidden.
- `users.channelSections.list`: `channel_sections[]{channel_section_id, name, type, emoji, next_channel_section_id (null on the tail), last_updated, is_redacted, channel_ids_page{channel_ids[], count}}`, top-level `cursor` (string). Types seen: `temporary_channels`, `salesforce_records`, `slack_connect` and others hidden. Every sampled `channel_ids_page` was empty.
- `subscriptions.thread.getView`: top level `has_more`, `max_ts`, `new_threads_count`, `total_unread_replies`, `threads_state{has_unreads, mention_count, channel_badges{thread_mentions, thread_unreads}, ...}`. Thread: `root_msg{channel, ts, thread_ts, latest_reply, reply_count, last_read, subscribed, ...}`, `latest_replies[]`. No `unread_replies`. Threads come newest `latest_reply` first; a page can hold fewer than `limit` with `has_more` true.
- `activity.feed`: items with `is_unread`, `feed_ts`, `key`, `item.type` (`at_channel`, `message_reaction`, `thread_v2` seen), `item.message{channel, ts, author_user_id?}` (author on few), `item.reaction{name, user}`, `item.bundle_info.payload.thread_entry{channel_id, latest_ts, thread_ts, unread_msg_count}`, `is_bot`.
- `files.list`: `files[]{id, name, title, mimetype, filetype, size, url_private, url_private_download, user, created, channels, groups, ims, mode}`, `paging` (4 numbers).
- Unverified (empty or inconclusive): `usergroups.list` items (empty), `pins.list` items (empty), `bookmarks.list` items (empty), `messages.list` bodies (empty `messages_data`), `chat.scheduledMessages.list` (`not_allowed_token_type`).

### History and replies order and paging

- `conversations.history` returns its array newest first. With no bounds: the newest `limit`; the cursor pages older.
- `latest=X` alone: the `limit` messages at or before X (`inclusive` decides X).
- `oldest=X` alone: the `limit` messages right after X (`inclusive` decides X), still newest first in the array; the cursor then pages newer. `has_more` is true when more exist after the page.
- `oldest` and `latest` together: the newest `limit` of the range, anchored at `latest`.
- The published docs say a range returns the most recent messages first and that `oldest` defaults to 0. The live notes above win. `oldest=0` is the same as no `oldest`, so a jump to the very beginning asks `oldest=0.000001` (the oldest `limit` messages, no paging). Not yet confirmed live. A jump to a day asks `oldest` just before that day's start (the first message on or after it), plus `latest` there with `inclusive` for the page above.
- `conversations.replies` with no bounds: the parent, then the newest `limit` replies, ascending within the page. The cursor pages toward older replies. The parent repeats on every page, on top of `limit`.
- `conversations.replies` with `oldest` and a cursor pages newer but skips replies (reproducible). Never page replies with `oldest`.
- `oldest=latest=X` with `inclusive=true` and `limit=1` returns message X.

### Writes (self DM, our client's params)

- Accepted: `chat.postMessage` with rich_text `blocks` and no `text` (bold and link kept; Slack derives `text`), `chat.postMessage` with `text`, `thread_ts` and `reply_broadcast=true`, `chat.update` with `blocks` (reply has `edited`), `chat.delete`, `reactions.add` and `.remove`, `pins.add` and `.remove`, `saved.add`, `saved.update` (`mark=completed` and `uncompleted`; reply carries `item`), `saved.delete`, `conversations.mark`, `subscriptions.thread.mark` (`read` 1 and 0).
- A thread reply carries `thread_ts` and `parent_user_id`. A `reply_broadcast` reply has subtype `thread_broadcast` and a `root` object (`reply_count`, `latest_reply`, `last_read`, `subscribed`, `reply_users`).
- Refused for the session token: `chat.scheduleMessage` (blocks and text) and `chat.scheduledMessages.list`, both `not_allowed_token_type`. `chat.deleteScheduledMessage` not run.
- Untested: `client_msg_id` (slack-live refuses the param), `files.getUploadURLExternal` and `files.completeUploadExternal` (slack-live offers only `files.upload`).

### Gateway

- Seen in 3 x 150 s: `hello{start, fast_reconnect, host_id, region}`, `reconnect_url{url}`, `pong{reply_to}`, `message` subtype `bot_message` (`bot_id`, `username`, no `user`; blocks of section, context, divider, image, rich_text).
- Not seen: every other event type, including own-write echoes, `user_change`, read-state, presence (slack-live sends only pings, so no presence subscription) and section events.

## VIPs and custom emoji

- VIPs: user pref `vip_users` (csv of user ids), read with `users.prefs.get`. The write is unconfirmed, the pref of "Always allow notifications from VIPs" unknown. Behaviour: `https://slack.com/help/articles/34963579361683-Add-contacts-as-VIPs`.
- `emoji.list`: an image URL or `alias:<name>` per name.
- Adding emoji: no upload call is documented. `admin.emoji.add` is for Enterprise admins only and takes a URL, so it is not used.
- `emoji_changed` (`https://docs.slack.dev/reference/events/emoji_changed/`): `subtype` `add` {`name`, `value`}, `remove` {`names[]`}, `rename` {`old_name`, `new_name`, `value`}. Absent or unknown: read `emoji.list` again.

## `markdown` block (documented)

https://docs.slack.dev/reference/block-kit/blocks/markdown-block

`{"type":"markdown","text":"..."}`, standard Markdown, mostly from apps and AI replies. All
markdown blocks of a payload share a 12,000 character limit. `block_id` is not kept.

Listed syntax: bold (`**`, `__`), italic (`*`, `_`), both nested and `***`, links (a link to a
Slack channel shows as the channel), unordered and ordered lists, task lists, strikethrough
(`~~`), headers (all levels one size), inline code, block quotes, code blocks with a language
(highlighted), `---` dividers, tables, images (shown as a link with the alt text) and backslash
escapes of punctuation.

The app parses it itself (`slack-core/src/markdown`): code is not highlighted, line breaks in a
paragraph are kept, and Slack's `<...>` tokens and `:emoji:` resolve as elsewhere. Whether
Slack sends a received message back as `markdown` or already turned into other blocks ("may
become several blocks after translation") is not documented.
