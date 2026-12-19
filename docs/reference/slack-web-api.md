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
