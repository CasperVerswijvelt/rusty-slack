# drafts.* and blocks.actions

**Unconfirmed.** Collected 2026-12-22 from public sources only: other people's clients, notes and captures. Nothing here has been sent from this project. Slack documents neither family for this use. Confirm in the live sitting (docs/live-testing.md), then note the date and what differed here.

Transport for both, as for our other calls: `POST https://<ws>.slack.com/api/<method>`, form body with `token`, plus the `d` cookie. JSON parameters are strings inside the form.

## Sources

| Key | Source | Kind |
|---|---|---|
| SLK | [gammons/slk, blocks_actions_ephemeral_send.json](https://github.com/gammons/slk/blob/8ff8ee25eba898e578835b3fd22f583dd255ab4e/docs/superpowers/specs/2026-10-12-slash-commands-captures/blocks_actions_ephemeral_send.json) | scrubbed web client capture of a press |
| SLKM | [gammons/slk, app-modals-research.md](https://github.com/gammons/slk/blob/8ff8ee25eba898e578835b3fd22f583dd255ab4e/docs/superpowers/specs/2026-10-12-app-modals-research.md) | notes on captures |
| SUC | [ClementWalter/slack-user-cli](https://github.com/ClementWalter/slack-user-cli/blob/30f8897fd247d7b601ed0d14e3885ffe6fc9fe61/slack_user_cli.py) | code, says it copies a captured click |
| ES | emacs-slack: [block element](https://github.com/emacs-slack/emacs-slack/blob/f14f74fd6b071eb4e376ccde7aa6b30683e006e4/slack-block-element.el), [room buffer](https://github.com/emacs-slack/emacs-slack/blob/f14f74fd6b071eb4e376ccde7aa6b30683e006e4/slack-room-buffer.el), [scheduled messages](https://github.com/emacs-slack/emacs-slack/blob/f14f74fd6b071eb4e376ccde7aa6b30683e006e4/slack-scheduled-messages-buffer.el) | code |
| SL | ankarhem/slackless: [apps and blocks](https://github.com/ankarhem/slackless/blob/e726e7bd3866db8cbe331fb25731e6927c39e407/docs/research/api-apps-blocks.md), [messaging](https://github.com/ankarhem/slackless/blob/e726e7bd3866db8cbe331fb25731e6927c39e407/docs/research/api-messaging.md) | research notes |
| TS | [tammersaleh/slack-cli, draft-messages.md](https://github.com/tammersaleh/slack-cli/blob/319c8131f88f467d8c8296eb64d03e008d8dff58/docs/draft-messages.md) | notes, says measured on a real workspace |
| IZ | [IzieStratt/izie-datamine, drafts.md](https://github.com/IzieStratt/izie-datamine/blob/bc31248512e2f897a88f6acf974523e9fed70331/website/public/__subdomains/vs/redocumented/docs/methods/drafts.md) | notes, says create, list and delete were run live |
| KB | [karbassi/slack-mcp, undocumented.py](https://github.com/karbassi/slack-mcp/blob/master/src/slack_mcp/tools/undocumented.py) | code |

## drafts.*

A scheduled message is a draft with a send time (`date_scheduled`). ES, IZ and TS agree.

### drafts.create

| Field | Value | Source |
|---|---|---|
| `blocks` | JSON array with a `rich_text` block. There is no `text` field | ES, IZ, TS, KB |
| `destinations` | JSON array with one `{"channel_id"}`, plus `thread_ts` for a reply. A user id gives `invalid_channel` | ES, IZ, TS |
| `date_scheduled` | unix seconds | ES, IZ, TS |
| `client_msg_id` | lower-case UUID v4, else `invalid_client_msg_id` | TS |
| `file_ids` | JSON array, `[]` for none. TS: leaving it out is `invalid_arguments`. IZ calls it optional | ES, TS |
| `is_from_composer` | `true` from Slack's own clients. IZ: anything else is `invalid_arguments`. TS sends `false` and it works | ES, IZ, TS |

Reply: `{ok, draft, files[]}`. Draft fields (TS): `id` (`Dr...`), `client_msg_id`, `user_id`, `team_id`, `date_created`, `date_scheduled`, `last_updated_ts` (six decimals), `last_updated_client`, `blocks`, `file_ids`, `is_from_composer`, `is_deleted`, `is_sent`, `destinations[{channel_id, user_ids}]`.

A conversation holds one active draft: a second create gives `attached_draft_exists` (TS).

### drafts.update and drafts.delete

- Update: the create fields plus `draft_id` and `client_last_updated_ts` (TS). IZ did not run it.
- Delete: `draft_id` and `client_last_updated_ts` only (ES, IZ, TS, KB).
- An update that sends a destination with both `channel_id` and `user_ids`, as Slack returns it for a DM, fails (TS).
- **The sources contradict each other on `client_last_updated_ts`.** TS and KB: the draft's own `last_updated_ts` padded to seven decimals. IZ: the current time with six decimals, because the draft's own value gives `draft_has_conflict` (perhaps it was sent unpadded). ES moves the dot so three digits follow it. slack-live sends the padded form, and the current time when asked with `"now"`.
- Errors: `draft_update_invalid`, `draft_delete_invalid` (already deleted), `draft_has_conflict`.

### drafts.list

`is_active=true`, `limit` (ES and TS send 100). Reply: `{ok, drafts[], files[], has_more}`, no cursor (TS). It lists drafts of every conversation. On Enterprise Grid the workspace token gets `team_is_restricted` for list, and probably for delete and update (IZ).

## blocks.actions

Sent when a button or menu in an app message is used.

| Field | Value | Source |
|---|---|---|
| `service_id` | the message's `bot_id` | SLK, SUC, ES |
| `app_id` | the message's `app_id` | SLK, SUC. ES leaves it out |
| `service_team_id` | the team that installed the app (SL), or the signed-in team (SUC) | SLK, SUC |
| `actions` | JSON array with one action: the element as the message has it (`type`, `action_id`, `text`, `value`, `style`) plus `block_id` | SLK, SUC, ES |
| `container` | see below | SLK, SUC, ES |
| `client_token` | `web-<unix ms>` | SLK, SUC |
| `state` | `{"values":{}}` for a button | SLK, SUC |
| `_x_reason` and other `_x_*` | tracking (`dispatch_action_to_developer`). ES works without | SLK, SUC |

- Container, blocks of the message itself: `{"type":"message","message_ts","channel_id","is_ephemeral":false}` (SUC, ES). **No public capture of this form was found**, only code.
- Container, blocks inside an attachment: `{"type":"message_attachment","message_ts","attachment_id":1,"channel_id","is_ephemeral"}` (SLK, captured on an ephemeral message).
- SUC adds `action_ts` to the action. SLK's capture has none.
- Menus add `selected_option`, `selected_user` and so on to the action, and SUC mirrors the choice in `state.values` (SL, SUC).
- `confirm` on an element is shown by the client before the call, and is not sent (SL).
- Reply: `{"ok":true}`. The result arrives over the gateway: `message_changed`, `message_deleted` or a `view_*` event (SL, SLKM).

## What the app sends

Only a button in an attachment of an app's ephemeral message, the captured form: `actions` is the element as received plus its `block_id`, `app_id` comes from `bots.info` and is left out without an answer, `service_team_id` is the signed-in team. A button with `confirm` or `url` is not sent. Every other control stays disabled.

## What slack-live sends

- `drafts.*`: the tables above. Text becomes one `rich_text` block, `is_from_composer` is `true`, `file_ids` is `[]`.
- A press: a button in the message's own blocks, without a link, without `action_ts` and `_x_*`. `service_team_id` is `bot_profile.team_id`, else the signed-in team. Attachment buttons and menus are refused.
