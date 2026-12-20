# Phase 8: composer and conversation details

Branch `phase-8`, worktree `/Users/casper.verswijvelt/rusty-slack-phase8` (its own `target/`). Every task runs one at a time in this worktree (disk: about 53 GB free at start, main checkout target 31 GB; no second worktree). Lands on `main` by the contract: rebase on main, `scripts/gate full`, fast-forward main, push main. Casper is away: every choice takes a default, logged under "## Phase 8 defaults" in `docs/review-later.md` (choice, alternative, cost of changing later) in the commit of the task that takes it. Slack's own behaviour is not a choice and is not logged.

Each task: tests first, one commit on `phase-8` (the plan tick goes in it). The pre-commit hook runs `scripts/gate fast`. While iterating run only the touched test files; heavy runs go through `~/dotfiles/claude/tools/heavy-slot` (exit 75: rerun the same command). Orchestrator runs `df -h /Users` before each wave and stops under 20 GB free. Under 28 GB before a task: `cargo clean -p rusty-slack -p slack-core -p slack-api -p slack-store -p slack-auth` in the worktree and delete `target/debug/incremental`.

Hard rules for every task:
- Never write to Casper's workspace: no real send, command, topic, rename, invite, kick, archive, leave, pref, DND or presence call. No Keychain probe. Tests use the mock HTTP server with recorded fixtures (fake ids) or the fake or demo source. Demo mode serves every new call locally.
- Secrets (token, `d` cookie) never in logs, errors, panics, fixtures, SQLite or files. The edge API body carries the token: never log the body or a request with it.
- Headless only (`scripts/run --demo --snap`, scene tests); no real notifications.
- No logic in `crates/app`: data decisions (triggers, ranking, parsing, permission rules, notification rules, document conversion) live in `slack-core` with tests. Only `crates/app` uses Rune. App code that maps the core document to Rune's `TextEdit` and back is a thin structural mapping only.
- Motion per `docs/motion.md`: popovers, menus and the autocomplete list appear at once and fade out over SHORT; panels and strips change size over MEDIUM; tab and content swaps through `ui/switcher.rs`; tokens only in `ui/motion.rs`. A control without a working action renders disabled.
- Demo shows every phase 8 feature. New demo content must not change the first view `scripts/check-snap` measures unless the task updates the check with measured values.
- Scroll bench stays green (`cargo test --release -p rusty-slack --test scroll_bench -- --ignored --nocapture`, p95 within its budget; run at T3a and at landing). CI green on macOS, Windows, Linux.
- File size rule: 800 lines per file (`crates/*/tests/file_size.rs`); split rather than grow past it.

## Scope

In: composer autocomplete (`@` people, user groups, `@here`, `@channel`, `@everyone`; `#` channels; `:` emoji standard and custom with the preferred skin tone; `/` commands; keyboard as Slack); rich text composer (Rune rich `TextEdit`: Cmd+B, I, U, Cmd+Shift+X, U (link), 9, C, Cmd+Option+Shift+C, Cmd+Shift+7, 8, Cmd+Shift+F apply markdown; the formatting strip with active states; Aa toggle; link dialog; paste of rich text (HTML clipboard through Rune) and links; inline edit, thread and New message composers use the same document); send, edit, retry and schedule as `rich_text` blocks; slash commands (built-ins /me, /shrug, /status, /away, /dnd, /remind, /mute, /leave, /invite, /topic; workspace commands through `chat.command` with an autocomplete list; ephemeral replies); conversation details (Cmd+Shift+I and the header name: About with topic, description, created by and edit; Members with add and remove where allowed; Integrations list; Settings with rename, notifications level and mute, leave and archive where allowed); channel notification bell (All new posts, Just mentions, Mute and hide, Temporarily mute); Do Not Disturb (pause with snooze rows and Custom, resume, schedule from Slack's prefs, zzz badge); Preferences > Notifications (level, keywords, schedule, sound); keyword highlight in message rows; notification decisions using all of it (levels, keywords, own user group mentions, DND, sound); follow-ups #44, #45, #46, #48.
Out: app modals opened by commands (`views.open`), Add an App, Make Channel Manager, convert to private, posting permissions, Huddles, Tabs and Automations tabs, the bell's Advanced settings modal, mobile overrides, VIPs, message sound choice, headings and dividers in rich text, the `warn_before_at_channel` confirm, issues #40, #41 (scheduled list, not the composer), #42, #43, #47, #49, #8, #12, #26, #29, #31, #37, #39. Small fixes in touched code are in scope; anything else becomes an issue.

References: `docs/reference/slack-web-api.md` "## Phase 8: composer, details, notifications" (255731c) and `docs/reference/slack-ui.md` "## Phase 8 reference (derived)" (7e483f6).

## Tasks

- [x] T0a API reference (255731c)
- [x] T0b UI reference (7e483f6)
- [x] P1 pure-move splits (#46 views.rs, demo/slack.rs) and this plan
- [x] T1a slack-api: blocks send and parse, commands, user groups, edge transport. Model: opus
- [x] T1b slack-api: conversation management, permissions, presence, DND, notification prefs, gateway events
- [x] T2a core: rich text document and its four converters (pure). Model: opus
- [x] T2b core: send, edit, retry, schedule with blocks; store field; drafts; demo. Model: opus
- [x] T3a app: rich composer (TextEdit mapping, strip, shortcuts, send, inline edit, thread and New message)
- [x] T3b app: link dialog, HTML and URL paste, typed markdown conversion, list keys
- [x] T4 core: autocomplete (triggers, sources, ranking, skin tone, user groups, people search)
- [x] T5 app: autocomplete popover for `@`, `#`, `:`, `/`
- [x] T6 core: slash commands (list, built-ins, `chat.command`, ephemeral replies)
- [x] T7 app: ephemeral reply rows and slash feedback
- [x] T8 core: conversation details (info, members, integrations, permissions, edits, leave, archive, live updates)
- [x] T10a core: notification prefs, levels, keywords, group mentions, sound, notify decision, writes. Model: opus
- [x] T10b core: DND state, schedule math, pause options, DND commands and view data. Model: opus
- [x] T9a app: details modal, About, Settings (with notifications and mute), edit dialogs, rename, leave and archive
- [x] T9b app: Members (add, remove) and Integrations tabs
- [x] T11a app: channel bell menu, DND menu and zzz badge
- [x] T11b app: Preferences > Notifications pane and keyword highlight
- [x] T12 follow-ups #44, #45, #48

Order is the list order (T10a and T10b run before T9a so Settings can show the notification level).

After each app task (T3a, T3b, T5, T7, T9a, T9b, T11a, T11b): a fresh critique agent compares demo snaps (light and dark) with `reference-shots/` and `docs/reference/slack-ui.md`; its blockers and majors become a fix wave by a fresh implementer before the next task, minors are listed here and go to the review fix wave. Then `my-review` over the branch, fix waves, landing, plan close.

Snaps of a non-default view: each app task adds a scene in `crates/app/tests/scenes.rs` (run `RUSTY_SLACK_SCENES=<dir> RUSTY_SLACK_ONLY=<name> cargo test -p rusty-slack --test scenes -- --ignored`) for every new surface, light and dark, documents the command in its report, and puts PNGs in the scratchpad `shots/` folder: /private/tmp/claude-502/-Users-casper-verswijvelt-rusty-slack/154736a9-a797-4ac3-990d-c4b93186b0c0/scratchpad/shots.

## Defaults

Each goes to docs/review-later.md "## Phase 8 defaults" in the commit of the task that takes it. T1a creates the heading directly after the "## Phase 7 defaults" block and before "## Phase 7 live check", quoting Casper's words as Phase 7 does, and puts a first line flagging D4 (edge `users/list`, see decisions.md's `users.list` ban) for Casper.

- D1 (T2b) Send, edit, retry and schedule as `rich_text` blocks with `client_msg_id` and no `text`, as the web client does; this is the documented choice the scope asked for · alt: mrkdwn `text` with `<@U..>` tokens (documented, lossy: no underline, lists or skin tones) · cost: one converter swap in core.
- D2 (T2b) Drafts keep storing text: the document is saved as mrkdwn with literal markers escaped and parsed back, so a draft loses underline only; mentions and emoji survive as tokens · alt: a blocks JSON column (needs a real migration of the drafts table) · cost: a migration.
- D3 (T1a, T4) `@` people beyond the users known locally come from the web-only edge `users/search` on `edgeapi.slack.com` · alt: local only (cache, channel members, DMs) · cost: none to drop; a new host carries the token in a JSON body.
- D4 (T1a, T8) Members: documented `conversations.members` with names from the users cache and `users.info`; on `enterprise_is_restricted` the web-only edge `users/list` (channel-scoped; not the banned `users.list`); Integrations: edge `users/list` with `filter=apps`, no `bots.info` fallback (an error shows the inline error line) · alt: no Integrations tab and no fallback · cost: one call; flagged for Casper.
- D5 (T8) Remove from channel is offered to workspace admins and owners, the channel creator, and in private channels to every member (no kick permission name is known); a refusal shows Slack's error · alt: always offer and let Slack refuse · cost: one rule.
- D6 (T6) Built-ins run locally with documented calls: `/me` (`chat.meMessage`), `/shrug` (appends ¯\_(ツ)_/¯ and sends), `/away` (toggles `users.setPresence`), `/status` (no text opens Set status, `clear` clears, `:emoji: text` sets; the built-in wins over the command list), `/dnd <n> minutes|hours` and `/dnd off` (`dnd.*`), `/mute`, `/leave`, `/invite`, `/topic`; `/remind` and every other command go through `chat.command`, so Slack's server parses `/remind` and files the reminder where Slack does · alt: parse `/remind` locally into `saved.add` (needs a message to attach the reminder to) · cost: a time grammar plus a carrier message. Flagged for Casper (his scope says "via Later").
- D7 (T6) Command replies and gateway ephemerals are in memory only and gone after a restart · alt: persist them · cost: a table.
- D8 (T8) Rename checks the name locally (Slack's rules and copy) and shows `name_taken` from the save; no 500 ms server check (`validate=true` is unprobed and might rename) · alt: the live check · cost: one call.
- D9 (T1b, T10a) Notification prefs are read from `client.userBoot` at boot and then from `users.prefs.get` at each sync (that read replaces the boot values; `pref_change` replaces one pref); written with web-only `users.prefs.setNotifications` (channel `desktop` with `sync=true` so mobile follows, as Slack does when mobile is unset; global level, keywords, mute), DND schedule with `users.prefs.set`; re-read after a write · alt: none documented · cost: none.
- D10 (T10a) Three global levels as the scope asks: Everything, Mentions and direct messages, Nothing; Nothing silences every desktop notification including DMs (Slack's current Preferences shows only the first two) · alt: two levels, Nothing read as mentions · cost: one radio and one branch.
- D11 (T10b, T11a) Pause notifications rows: 30 minutes, 1 hour, 2 hours, Until tomorrow (the schedule's end, else 09:00), Until next week (Monday at that time), Custom (the phase 7 date and time modal) · alt: Slack's live list (unconfirmed) · cost: one function.
- D12 (T10a) "Mute all sounds from Slack" (`mute_sounds`) turns the system notification sound off; no message sound choice · alt: a sound picker · cost: bundled sounds.
- D13 (T11a) No Advanced settings modal behind the bell · alt: the modal of switches · cost: a modal.
- D14 (T2a, T3a) Emoji in the field: a standard emoji is a pill showing its glyph (with tone), a custom emoji a `:name:` pill · alt: images inside the field · cost: inline images in Rune's editor.
- D15 (T10a) Own user group mentions come from documented `usergroups.list include_users=true` (membership found locally), not web-only `usergroups.membership` · alt: the web-only call · cost: none.

Decide yourself (no log): icons, tooltip copy the references leave open, file splits, test helper names, private function names, scene names.

## Preflight (orchestrator, read only, against 9754954)

- Rune at f3cee29: `TextEdit::rich()`, `Mark` (Bold, Italic, Underline, Strike, Code, Link, Pill, Color), `Block` (Paragraph, Bullet, Numbered, Quote, Code, ...), `toggle_mark`, `set_link`, `insert_pill`, `replace_with_pill`, `pills()`, `range`, `set_caret`, `set_selection`, `TextEdit::from_html` and `to_html` (`crates/rune-edit/src/document.rs`), `ClipboardContent::html()`, key interception `El::on_key_preview`, caret rect `Cx::caret(key)` (doc-hidden). rune-edit has no `rich` feature flag (its only feature is `json`). Checkout: `~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/f3cee29/crates/`.
- Current send: `Client::post_message` (`slack-api/src/client.rs:340`) text only; `encode_outgoing` (`core/src/compose.rs:10`); `sync/serve.rs:577`; `RetrySend` (`sync/command.rs:69`) and `add_local` keep text; phase 7 scheduling uses `chat_schedule_message` (text). Drafts: `core/src/drafts.rs`, text column. Received `rich_text` blocks are dropped (`slack-api/src/types/blocks.rs:66`). `MessageRecord` in `crates/store/src/records.rs:65`, cache VERSION in `crates/store/src/schema.rs` (bump allowed; drafts table untouched).
- Emoji: the `emojis` 0.7 crate (`skin_tones()`, `with_skin_tone()`), `search_emoji` and `emoji_groups` in `compose.rs`, `CustomEmoji` in `custom_emoji.rs`. No skin tone pref read yet.
- Users: `Model.users`, `users.info`; no user groups; no enterprise id modelled (edge scope id = team id unless userBoot carries `enterprise_id`; T1a parses it). Presence in `Model.presence`.
- Notify: `core/src/notify.rs:62` `should_notify`; `app/src/notify.rs:86` always sound. Mute already exists: `Model.muted`, `muted_in_pref` (`slack-api/src/types.rs:410`), `store.replace_muted`, boot read (`core/src/model/mod.rs:364`), merged from `muted_channels` and `all_notifications_prefs` (test at `core/tests/realtime.rs:2243`). T10a reuses it. `pref_change` handled (`realtime.rs:287`); `dnd_updated`, `channel_rename`, `member_joined_channel`, topic and purpose subtypes are not.
- Header: `channel_header.rs` name already clickable for channels, opening a menu with "Leave channel" (`section_menus.rs:127`); T9a replaces that click with the details modal. Cmd+Shift+I is free (`keys.rs:142`).
- Menus: `menu.rs` supports one submenu level. User menu: `workspace_menu.rs`. Preferences: `ui/prefs.rs` (Themes only), `core/settings.rs`.
- Demo: `core/src/demo/` (`DemoSource`, `demo/slack.rs` 717 lines: P1 splits it). `views.rs` 800 lines (#46: P1 splits it).
- Composer strip and bottom row exist with every format button disabled (`composer.rs:345-382`, `:514-553`).

## UI task check

- T3a/T3b rich composer. Goal: format a message as in Slack and send it. States: empty (placeholder, strip buttons enabled, inactive), typing, selection (active marks shown), link dialog open, sending (field clears at once as today), failed send (existing restore path, now restoring the document). Motion: strip hide and show by Aa is a size change over MEDIUM; button active state fades over SHORT. Components: existing composer, `modal.rs` for the link dialog.
- T5 autocomplete. Goal: insert a person, group, channel, emoji or command without leaving the keyboard. States: opening (local rows at once), remote results landing (rows added in place, selection kept by key), no match (popover closes), offline help line, long names (ellipsis). Motion: appears at once, fades out over SHORT. Components: a new `ui/autocomplete.rs` (no existing popover anchored to the composer).
- T7 ephemeral rows. Goal: see what a command answered. States: present, dismissed (row removed instantly as a message delete does).
- T9a/T9b details. Goal: read and change a channel's details without leaving the conversation. States: loading (known channel data at once, members and permissions fill in), error (inline line with Try again), long topic (wraps), saving (as the status modal), refused (toast, revert). Motion: as existing modals; tab swaps through `switcher.rs`. Components: `modal.rs`, `form_modal.rs`, `menu.rs`.
- T11a bell and DND. Goal: change how loudly a channel or the app notifies. States: current level checked, saving (optimistic), refused (toast and revert), paused (Resume row, zzz badge).
- T11b preferences. Goal: set global level, keywords, schedule and sound. States: loaded, saving per control, refused (toast, revert).

## P1 pure-move splits

Files: `crates/core/src/views.rs` (800 lines) into submodules by view (`views/` directory); `crates/core/src/demo/slack.rs` (717) into `demo/slack/` modules by area. Adds this plan file.
Tests: none new; `cargo test -p slack-core` green.
Acceptance: every touched file under 650 lines, no public path change outside the crate (re-exports), fast gate green. #46 closes at landing.

## T1a slack-api: blocks send and parse, commands, user groups, edge transport. Model: opus

Files: `crates/slack-api/src/client.rs` (or new `methods/compose.rs`, `methods/edge.rs`), `types/` (new `types/rich_text.rs`, `types/commands.rs`), `types/blocks.rs` (keep `rich_text` instead of dropping it), `crates/core/src/source.rs` and `source/` (trait defaults returning `Err(Unsupported)`, impl forwards), tests `crates/slack-api/tests/compose.rs` with fixtures.
Interfaces:
- `RichTextBlock` serde types per the reference (section, list with style, indent, offset, border; quote; preformatted; text with style, link, user, usergroup, channel, broadcast, emoji with unicode or skin_tone; unknown element kept as `Other(serde_json::Value)` and serialised back unchanged), false styles omitted. `Message` gains `rich_text: Vec<RichTextBlock>` (from `blocks`), `client_msg_id`, `is_ephemeral`, and keeps `subtype` (`me_message`, `channel_topic`, `channel_purpose`, `channel_name`).
- `Client::post_blocks(channel, blocks, client_msg_id, thread_ts, broadcast) -> Result<PostedMessage>`; `update_blocks(channel, ts, blocks)`; `schedule_blocks(channel, post_at, blocks, thread_ts) -> ScheduledMessage` (documented `chat.scheduleMessage` takes `blocks`); `me_message(channel, text) -> ts`.
- `chat_command(channel, command, disp, args: Option<&[RichTextBlock]>, thread_ts, client_token) -> CommandReply{response: Option<String>}` (errors kept as their code); `app_commands() -> Vec<SlashCommand{name, desc, usage, kind, app_name, aliases, canonical_name, runnable_in_thread}>` with fallback `commands.list` on `unknown_method`.
- `usergroups_list(include_users: bool) -> Vec<UserGroup{id, handle, name, description, user_count, users}>` (`include_count=true`, `include_disabled=false`).
- Edge transport: a configurable edge base (default `https://edgeapi.slack.com`, overridable for tests like the media base, loopback only), `edge_users_search(scope_id, query, count, channel) -> Vec<User>`, `edge_channel_users(scope_id, channel, filter: EdgeFilter{Everyone, Apps}, marker) -> (Vec<User>, Option<String>)`; JSON body with the token, `d` cookie; error text never contains the body or token. `UserBoot` gains optional `enterprise_id` (scope id = enterprise id, else team id).
Tests: `post_blocks_sends_blocks_and_client_msg_id_without_text`, `rich_text_serialises_styles_only_when_set`, `rich_text_unknown_element_round_trips`, `emoji_element_has_unicode_or_skin_tone`, `message_keeps_rich_text_blocks`, `update_blocks_sends_blocks`, `schedule_blocks_sends_blocks_and_post_at`, `me_message_posts_text`, `chat_command_sends_disp_client_token_and_blocks_args`, `chat_command_blank_args_sends_no_blocks`, `app_commands_parses_list`, `app_commands_falls_back_to_commands_list`, `usergroups_list_parses_handles_and_users`, `edge_search_posts_json_to_edge_host`, `edge_error_never_contains_token`, `edge_refuses_other_hosts`, `edge_channel_users_pages_by_marker`, `message_keeps_client_msg_id_and_ephemeral`, `userboot_reads_enterprise_id`.
Acceptance: tests green, fast gate green; creates "## Phase 8 defaults" (with the D4 flag line) and logs D3.

## T1b slack-api: conversation management, permissions, presence, DND, prefs, gateway events

Files: new `crates/slack-api/src/methods/conversations.rs`, `methods/notify.rs`, `types/details.rs`, `types/dnd.rs`; `gateway/events.rs`; `crates/core/src/source*` trait defaults; tests `crates/slack-api/tests/details.rs`, `tests/notify_prefs.rs`, gateway tests.
Interfaces:
- `conversation_info(channel) -> ConversationInfo{id, name, is_private, is_general, is_archived, is_member, is_im, is_mpim, is_org_mandatory, creator, created, topic{value, creator, last_set}, purpose{..}, num_members}`; `conversation_members(channel, cursor) -> (Vec<String>, Option<String>)`; `conversation_invite(channel, users)`; `conversation_kick(channel, user)`; `conversation_rename(channel, name) -> String` (normalised name); `set_topic(channel, topic)`; `set_purpose(channel, purpose)`; `archive(channel)`; leave exists.
- `permissions_info(user, channel: Option<&str>, names) -> Vec<String>`; `set_presence(away: bool)`.
- `dnd_info() -> DndInfo{dnd_enabled, next_start, next_end, snooze_enabled, snooze_end, snooze_indefinite}`; `dnd_set_snooze(minutes) -> DndInfo`; `dnd_end_snooze()`.
- `prefs_get(names)` exists (`users_prefs_get`): reuse. `prefs_set_many(prefs: &Map)` (`users.prefs.set prefs=<JSON>`); `prefs_set_notification(name, value, target: NotifyTarget{Global, Channel(String)}, sync: bool)` (`users.prefs.setNotifications`, `global`, `channel_id`, `sync`).
- Gateway events: `dnd_updated` (own status), `channel_rename`/`group_rename`, `channel_archive`/`channel_unarchive` (and group), `member_joined_channel`/`member_left_channel`, `subteam_created|updated|deleted|members_changed|self_added|self_removed` (one refetch signal), message subtypes `channel_topic`, `channel_purpose`, `channel_name` keep text and subtype; ephemeral message events kept with `is_ephemeral`.
Tests: `info_parses_creator_topic_and_purpose`, `members_pages`, `invite_sends_csv_users`, `kick_sends_user`, `rename_returns_normalised_name`, `set_topic_and_purpose_send_text`, `archive_sends_channel`, `permissions_info_sends_json_names`, `set_presence_sends_away_or_auto`, `dnd_info_parses_snooze_and_schedule`, `set_snooze_sends_minutes`, `prefs_set_many_sends_json`, `set_notification_channel_sends_channel_and_sync`, `set_notification_global_sends_global_true`, `gateway_parses_dnd_rename_archive_member_events`, `gateway_parses_subteam_events`, `gateway_keeps_topic_subtype`.
Acceptance: tests green, fast gate green.

## T2a core: rich text document and converters. Model: opus

Files: new `crates/core/src/richtext/` (`mod.rs` model, `blocks.rs`, `mrkdwn_out.rs`, `mrkdwn_in.rs`, `markdown_typing.rs`), tests `crates/core/tests/richtext.rs`.
Interfaces:
- `Doc { blocks: Vec<DocBlock> }`; `DocBlock::{Paragraph(Vec<Inline>), List{ordered, indent: u8, offset: u32, border: bool, items: Vec<Vec<Inline>>}, Quote(Vec<Inline>), Code(String), Other(serde_json::Value)}`; `Inline::{Text{text, style: Style{bold, italic, underline, strike, code}}, Link{url, text: Option<String>, style}, User(String), Channel(String), Group(String), Broadcast(Here|Channel|Everyone), Emoji{name, skin_tone: Option<u8>}, Other(serde_json::Value)}`. Consecutive list items of one style and indent form one list block (Slack). `Other` round-trips unchanged so an edit never drops content it does not draw.
- `Doc::to_blocks(&self, custom: &CustomEmoji) -> Vec<RichTextBlock>` (standard emoji get `unicode` from the `emojis` crate with tone; custom get `name` only; skin_tone only without unicode); `Doc::from_blocks(&[RichTextBlock]) -> Doc`; `Doc::to_mrkdwn(&self, names: &impl NameLookup) -> String` (optimistic row text, `initial_comment` for files); `Doc::to_draft(&self) -> String` (mrkdwn with literal markers escaped and mentions as `<@U..>` tokens, D2) and `Doc::from_draft(&str) -> Doc`; `Doc::from_mrkdwn(&str) -> Doc` (edit of a text-only message, Cmd+Shift+F); `is_empty`, `plain_len`.
- `fn markdown_trigger(before_caret: &str) -> Option<MarkdownConversion{range: Range<usize> (char offsets), style}>` for typed `*b*`, `_i_`, `~s~`, `` `c` `` closing markers (reference rule: opening marker at line start or after whitespace or punctuation).
Tests: `doc_to_blocks_bold_italic_strike_code_underline`, `doc_to_blocks_merges_list_items`, `doc_to_blocks_nested_list_indent_and_offset`, `doc_to_blocks_quote_and_code_block`, `doc_to_blocks_mentions_and_broadcast`, `doc_to_blocks_emoji_standard_custom_and_tone`, `doc_from_blocks_round_trips`, `doc_keeps_unknown_elements`, `doc_to_mrkdwn_escapes_and_tokens`, `doc_from_mrkdwn_parses_markup_lists_quote_code`, `doc_from_mrkdwn_leaves_unclosed_markers`, `draft_keeps_literal_markers`, `old_plain_draft_loads_unchanged`, `draft_keeps_mention_and_emoji_tokens`, `typed_markers_convert_at_closing_marker`, `typed_marker_inside_word_does_not_convert`.
Acceptance: tests green; pure code, no sync changes.

## T2b core: send, edit, retry and schedule with blocks. Model: opus

Files: `crates/core/src/compose.rs`, `sync/serve.rs` (send and edit), `sync/command.rs` (retry), phase 7 schedule path (`sync/scheduled.rs` or wherever `chat_schedule_message` is called), New message send, `drafts.rs`, `crates/store/src/records.rs` and `schema.rs` (`MessageRecord` gains the rich_text blocks as JSON; VERSION bump; drafts table untouched), `demo/` (serves `post_blocks`, `update_blocks`, `schedule_blocks`), tests `crates/core/tests/send_blocks.rs`.
Interfaces:
- `Command::SendDoc{conversation, thread, doc, broadcast}` used by every composer (channel, thread, New message); generates `client_msg_id` (UUID v4); the pending local row carries the `Doc` and the id and shows `to_mrkdwn`; the echo is matched by `client_msg_id` (text match stays as fallback). `RetrySend` resends the same blocks with the same `client_msg_id`. A send with files keeps the documented upload path with `initial_comment = to_mrkdwn`.
- `Command::EditDoc{conversation, ts, doc}` with `update_blocks`; the inline edit opens with `Doc::from_blocks` when the message has rich_text blocks, else `from_mrkdwn(text)`.
- Schedule: the phase 7 schedule commands take a `Doc` and call `schedule_blocks`.
- Drafts: `to_draft` / `from_draft` (D2). A failed send restores the `Doc` into the composer (existing restore rules: only when the field is empty or still equal).
- Errors: `msg_too_long` and other refusals keep today's failed-row path with Slack's error text.
Tests: `send_doc_posts_blocks_with_client_msg_id`, `send_doc_echo_matches_by_client_msg_id`, `retry_resends_blocks_with_same_client_msg_id`, `edit_doc_sends_update_blocks`, `edit_opens_from_blocks_when_present`, `edit_keeps_unknown_elements`, `schedule_doc_sends_blocks`, `new_message_sends_doc`, `send_with_files_uses_mrkdwn_comment`, `draft_round_trips_doc`, `failed_send_restores_doc`, `message_record_keeps_rich_text`.
Acceptance: tests green; demo sends, edits and schedules work; `scripts/run --demo --snap` first view unchanged; logs D1, D2.

## T3a app: rich composer

Files: `crates/app/src/ui/composer.rs`, `edit_flow.rs`, New message composer, new `ui/richtext_edit.rs` (Doc to and from `TextEdit` marks, blocks and pills: pill id `user:U..`, `channel:C..`, `group:S..`, `broadcast:here`, `emoji:<name>:<tone>`), scenes in `crates/app/tests/scenes.rs`, flow tests `crates/app/tests/composer_rich.rs`.
Behaviour: every composer (channel, thread, New message) and the inline edit use `TextEdit::rich()`; strip buttons call `toggle_mark` or set the block and show active state from `active_marks` and the caret's block; shortcuts from the reference table (Cmd+B, I, U, Cmd+Shift+X, C, Cmd+Option+Shift+C, 7, 8, 9; Cmd+Shift+F applies `Doc::from_mrkdwn` to the field text); Aa toggles the strip (size over MEDIUM, kept for the app run); send builds a `Doc` and sends `SendDoc`; Enter sends, Shift+Enter new line. Run the scroll bench (release) and report p95.
Tests (headless runtime): `bold_shortcut_marks_selection`, `strip_button_shows_active_mark`, `bullet_shortcut_makes_list`, `aa_hides_strip`, `send_sends_doc_with_marks`, `edit_field_loads_rich_message`, `apply_markdown_converts_field`.
Scenes: `composer_rich_light|dark` (bold, italic, code, a list, a quote, a link in the field, strip active).
Acceptance: tests green, scenes rendered, bench within budget; logs D14.

## T3b app: link dialog, paste, typed markdown, list keys

Files: new `ui/link_dialog.rs`, `ui/richtext_edit.rs`, `composer.rs`, tests `crates/app/tests/composer_rich.rs`, scenes.
Behaviour: Cmd+Shift+U and the link button open the link dialog (Text, Link, Save; "Edit link" on a link; reference copy); paste: HTML clipboard through `TextEdit::from_html` mapped into the field (marks, lists, links kept; unsupported structure flattened to text), a URL pasted over a selection makes a link, plain text pastes as text; typed markers convert through core `markdown_trigger`; Enter in a list continues it, Enter on an empty item leaves the list, Tab and Shift+Tab indent in a list.
Tests: `link_dialog_sets_link`, `link_dialog_edits_existing_link`, `paste_html_keeps_bold_and_list`, `paste_url_over_selection_links`, `typed_star_converts_to_bold`, `enter_continues_list_and_empty_item_leaves`, `tab_indents_list_item`.
Scenes: `link_dialog_light|dark`.
Acceptance: tests green; critique passes.

## T4 core: autocomplete

Files: new `crates/core/src/autocomplete/` (`mod.rs` trigger and state, `people.rs`, `channels.rs`, `emoji.rs`, `commands.rs`), sync loaders for user groups (at sync and on the `subteam_*` signal) and the `preferred_skin_tone` pref, `demo/` (user groups, edge search, skin tone), tests `crates/core/tests/autocomplete.rs`.
Interfaces:
- `struct FieldText { text: String /* pills as U+FFFC */, caret: usize /* char index */, in_code: bool /* caret inside a code mark or code block */ }`; `fn trigger(field: &FieldText) -> Option<Trigger{kind: People|Channel|Emoji|Command, query: String, start: usize /* char index of the trigger character */}>` per the reference (`@` and `#` at once after whitespace or field start; `:` plus 2 characters; `/` only at char 0; none when `in_code`).
- `Autocomplete` state per composer: `open(trigger)`, `update(trigger)` (Space rules: `@` and `#` stay open while a match is left, `:` closes on Space), `rows() -> Vec<AcRow{key, kind, primary, secondary, icon: AcIcon, context: Option<String>}>` (max 25, order per reference), `selected`, `move_up/down` (wrap), `accept() -> Insertion::{Pill{id, label, trailing_space}, Text(String)}` with the char range to replace, `close()`. Selection kept by row key when rows change.
- People: local users (channel members first, then others) matched on display name, real name, handle prefix and word starts; user groups by handle and name; `@here`, `@channel` (also "group"), `@everyone` only in `#general`; then edge search results merged without duplicates (`Command::AutocompleteSearch`; one in flight per composer, stale answers dropped, an edge error leaves local rows).
- Channels: local channels, members first, then known non-member, archived last; `#` or lock.
- Emoji: standard and custom on name and aliases, frequent first (quick reactions frecency), glyph with the preferred skin tone (pref read leniently: 1 to 6, `"skin-tone-3"`, or a hex), custom as image key.
- Commands: built-ins plus the loaded list through a `CommandSource` trait (empty until T6).
Tests: `trigger_at_sign_after_space`, `no_trigger_inside_word_or_code`, `emoji_trigger_needs_two_chars`, `slash_only_at_field_start`, `trigger_offsets_count_pills_as_one_char`, `space_keeps_people_open_while_match_left`, `space_closes_emoji`, `people_match_display_and_real_name`, `people_lists_members_first`, `broadcasts_listed_and_everyone_only_in_general`, `usergroup_matches_handle`, `remote_results_merge_without_duplicates_and_keep_selection`, `stale_search_answer_dropped`, `edge_error_keeps_local_rows`, `channel_rows_members_then_others_then_archived`, `emoji_applies_preferred_skin_tone`, `skin_tone_pref_forms_parse`, `emoji_custom_row_has_image`, `selection_wraps`, `accept_person_gives_pill_with_space`, `max_25_rows`.
Acceptance: tests green; demo has 2 user groups, a skin tone pref, and edge search serves demo people not in the cache.

## T5 app: autocomplete popover

Files: new `crates/app/src/ui/autocomplete.rs`, `composer.rs` (key preview: Up, Down, Tab, Enter, Esc while open; text and caret changes build `FieldText` and call core), the `@` and `/` bottom-row buttons become enabled (insert the character and open the list), scenes, tests `crates/app/tests/autocomplete.rs`.
Look: per the reference table (container, widths, 32 rows, 60 command rows, help bar, selected fill, person avatar 20, channel glyph, emoji glyph 20, user groups, broadcasts with descriptions), anchored to the composer's left edge 4 above it (thread composer too).
Tests: `typing_at_opens_people_list`, `down_and_enter_insert_pill`, `esc_closes_then_enter_sends`, `tab_accepts`, `colon_two_chars_opens_emoji`, `slash_at_start_opens_commands`, `click_row_inserts`.
Scenes: `autocomplete_people_light|dark`, `autocomplete_emoji_light|dark`, `autocomplete_channels_light`, `autocomplete_commands_light|dark`.
Acceptance: tests green; scenes rendered; critique passes.

## T6 core: slash commands

Files: new `crates/core/src/slash/` (`mod.rs` parse and dispatch, `builtins.rs`, `dnd_args.rs`, `errors.rs`), sync loader for the command list (at sync, in memory), ephemeral rows in the message model (in memory, per conversation and thread), `demo/` (command list with 2 app commands, `chat.command` replies), tests `crates/core/tests/slash.rs`.
Interfaces:
- `fn parse(doc: &Doc) -> Option<SlashInput{command, args_doc, disp}>` (only at the start of the first paragraph).
- `fn plan(input, ctx) -> SlashAction::{Me(text), PostDoc(doc) /*shrug*/, OpenStatus, ClearStatus, SetStatus{emoji, text}, Presence(Away|Auto), DndSnooze(minutes), DndOff, Mute{channel, muted}, Leave(channel), Invite{channel, users}, Topic{channel, text}, Remote{command, disp, args, app_id}, Error(String)}` per D6. Names not in the list go Remote (Slack answers `unknown_command`); a name Slack called unknown in the same channel within the last 30 s fails locally without a call; a command with `runnable_in_thread=false` run in a thread fails locally with Slack's copy.
- `chat.command` sends a fresh `client_token` (UUID); errors map to the reference copy (`restricted_action`, `unknown_command`, `restricted_in_threads`, `dispatch_failed`, other "failed with the error <code>"; `silence_error` shows nothing).
- `fn dnd_minutes(args) -> Option<DndArg::{Minutes(u32), Off}>` ("30", "30 minutes", "for 15 mins", "1 hour", "2 hours", "off"); other forms go Remote.
- `Command::RunSlash{conversation, thread, doc}`; `EphemeralRow{id, conversation, thread, text, from}`; `Command::DismissEphemeral(id)`; a new command in a conversation drops that conversation's earlier command feedback.
- `/invite` takes user pills (ids); typed names that are not pills give an error row.
Tests: `parse_only_at_start`, `me_uses_me_message`, `shrug_appends_and_posts`, `status_forms`, `status_builtin_wins_over_list`, `away_toggles_from_current_presence`, `dnd_args_forms`, `dnd_unknown_form_goes_remote`, `mute_toggles_channel`, `invite_uses_pill_ids`, `topic_sets_topic`, `remind_goes_remote`, `remote_sends_client_token`, `remote_reply_shows_ephemeral`, `error_codes_map_to_copy`, `unknown_within_30s_fails_locally`, `not_runnable_in_thread_fails_locally`, `next_command_replaces_feedback`, `dismiss_removes_row`, `gateway_ephemeral_message_shows_row`, `command_list_merges_builtins_and_apps`.
Acceptance: tests green; logs D6, D7.

## T7 app: ephemeral rows and slash feedback

Files: `crates/app/src/ui/messages.rs` (or a new `ui/ephemeral.rs`), composer send path (a `/` command runs `RunSlash`), scenes, tests `crates/app/tests/slash.rs`.
Look: "Only visible to you" label with an eye glyph above the row (reference), Slackbot or app avatar, "Dismiss message" link; no hover actions except Dismiss.
Tests: `slash_command_runs_and_shows_reply`, `dismiss_removes_reply`, `status_command_opens_status_modal`.
Scenes: `ephemeral_light|dark`.
Acceptance: tests green; critique passes.

## T8 core: conversation details

Files: new `crates/core/src/details/` (`mod.rs` state and commands, `perms.rs`, `members.rs`, `rename.rs`), `realtime*` for the new events, view data (`views/` after P1), `demo/` (info, members, integrations, permissions, edits), tests `crates/core/tests/details.rs`.
Interfaces:
- `Command::OpenDetails{conversation, tab}`; `DetailsView{conversation, title, is_private, is_dm, topic, description, created_by: Option<(name, date_label)>, members: Loadable<Vec<MemberRow{user, name, real_name, presence, is_self, can_remove}>>, integrations: Loadable<Vec<AppRow{name, icon, tagline}>>, can_rename, can_archive, can_leave, can_edit_topic, member_count, notify: ChannelBell (from T10a; a placeholder until then), error}`; members filtered by a query through core (`set_member_query`).
- Commands: `SetTopic`, `SetPurpose`, `Rename{name}` (core normalises per the reference: lowercase, strip leading `#`, spaces to `-`; validates with Slack's copy; D8), `Invite{users}`, `Remove{user}`, `Leave`, `Archive`; optimistic where the outcome is certain, else on success; a refusal reverts and gives the reference copy as a toast.
- Permissions: `permissions.info` once per open (`RENAME_CHANNEL`, `ARCHIVE_CHANNEL`), plus the reference's local rules (no archive for DMs, `#general`, org-mandatory, archived, or non-member unless admin); remove per D5.
- Live: `channel_rename`, `channel_archive`/`unarchive` (the open modal shows the archived state), `member_joined_channel`, `member_left_channel`, `channel_topic` and `channel_purpose` messages update the model, the open details and the header topic.
Tests: `details_view_has_topic_description_created_by`, `members_load_pages_and_names`, `members_fallback_to_edge_on_enterprise_restricted`, `member_query_filters`, `integrations_from_edge_apps`, `integrations_error_shows_line`, `rename_normalises_and_validates`, `rename_error_name_taken_copy`, `archive_rules_general_dm_archived_nonmember_admin`, `remove_offered_per_rules`, `refused_remove_reverts`, `set_topic_updates_header`, `topic_message_event_updates_topic`, `member_events_update_list_and_count`, `leave_from_details_leaves`, `archive_marks_archived`.
Acceptance: tests green; logs D4, D5, D8.

## T10a core: notification prefs and decision. Model: opus

Files: new `crates/core/src/notify_prefs/` (`mod.rs` model and parsing, `levels.rs`, `keywords.rs`), `notify.rs` (decision), `realtime.rs` (`pref_change`), sync (prefs read per D9), user group membership from T4's loaded groups (`include_users=true`), keyword highlight ranges for rows, view data for the bell and the Preferences pane, `demo/`, tests `crates/core/tests/notify_prefs.rs`, extend notify tests.
Interfaces:
- `NotifyPrefs{global: Level::{Everything, Mentions, Nothing}, mpdm: Level, keywords: Vec<String>, mute_sounds, channels: HashMap<id, ChannelPrefs{desktop: Option<Level>, temp_mute_until: Option<i64>}>}` parsed leniently from `all_notifications_prefs` (string or object; "true"/"false" or bool; `everything|mentions_dms|nothing`), `global_keywords` falling back to `highlight_words`, `mute_sounds`. Mute stays in the existing `Model.muted` (merged as today).
- `should_notify`: muted or temp muted → none; level (channel, else global; group DMs use `mpdm`) Everything → every message, Mentions → mentions of you, your user groups (`<!subteam^S..>` with you in the group), broadcasts and keywords (case-insensitive whole word), Nothing → none (D10, DMs included); DMs at Everything or Mentions notify; DND is consulted through a `dnd_active` hook (T10b fills it; false until then). `Notification` gains `sound: bool = !mute_sounds` (D12); app `notify.rs` passes it.
- Commands: `SetChannelLevel{channel, level}` (writes `desktop`, `sync=true`), `SetMuted{channel, muted}` (writes `muted`; unmute also removes the id from the legacy `muted_channels` pref with `users.prefs.set` when it is listed there, so the merge cannot keep it muted), `TempMute{channel, until}` (`temp_mute_expiration_ts`), `SetGlobalLevel`, `SetKeywords`, `SetMuteSounds`; optimistic state for the clicked control, revert and toast on refusal, re-read after success (D9).
- `fn keyword_ranges(text, keywords) -> Vec<Range>` used by row building so rows carry highlight spans.
- View data: `ChannelBell{level, muted, temp_muted_until_label}`, `NotifyPane{global, keywords_text, mute_sounds}` (schedule part from T10b).
Tests: `parses_all_notifications_prefs_string_and_object`, `level_values_parse`, `keywords_from_global_or_highlight_words`, `notify_everything_level_notifies_all`, `notify_mentions_level_and_keywords`, `notify_own_group_mention`, `notify_nothing_level_silent_including_dms`, `mpdm_uses_mpdm_level`, `notify_sound_follows_mute_sounds`, `temp_mute_expires`, `set_channel_level_writes_desktop_with_sync`, `unmute_with_legacy_muted_channels`, `refused_level_reverts_optimistic_state`, `pref_change_reloads_prefs`, `prefs_get_replaces_boot_values`, `keyword_ranges_whole_words_case_insensitive`.
Acceptance: tests green; logs D9, D10, D12, D15.

## T10b core: DND. Model: opus

Files: `crates/core/src/notify_prefs/dnd.rs` and `schedule.rs`, sync (`dnd.info` at sync), `realtime.rs` (`dnd_updated`), `notify.rs` hook, `demo/`, tests `crates/core/tests/dnd.rs`.
Interfaces:
- `DndSchedule{enabled, days: Days::{Every, Weekdays, Custom([DaySchedule; 7])}, start: (h, m), end: (h, m)}` parsed from `dnd_enabled`, `dnd_start_hour`, `dnd_end_hour` ("H:MM", unpadded allowed), `dnd_days`, `dnd_enabled_<day>`, `dnd_before_<day>`, `dnd_after_<day>`; `to_prefs() -> Map` for `users.prefs.set`.
- `DndState{snooze_until: Option<i64> /* None = off */, snooze_indefinite, schedule}`; `fn dnd_active(now, tz) -> bool` (window may cross midnight; local time in the user's zone, DST safe); `fn pause_options(now, tz, schedule) -> Vec<PauseOption{label, until}>` (D11); `fn paused_label(now)` ("Notifications paused until 14:30").
- Commands: `Snooze{until}` (`dnd.setSnooze` minutes rounded up), `EndSnooze`, `SetSchedule(DndSchedule)`; `dnd_updated` and `dnd.info` set the state.
- View data: `DndMenu{paused_until_label, options}`, rail badge flag, schedule part of `NotifyPane`.
Tests: `schedule_hour_parses_unpadded`, `schedule_weekdays_and_custom_days`, `schedule_window_crosses_midnight`, `dnd_active_in_schedule_and_snooze`, `dnd_active_across_dst`, `snooze_indefinite`, `pause_options_until_tomorrow_and_next_week`, `snooze_rounds_minutes_up`, `dnd_updated_sets_snooze`, `notify_none_while_dnd`, `schedule_to_prefs_round_trips`.
Acceptance: tests green; logs D11.

## T9a app: details modal, About, Settings

Files: new `crates/app/src/ui/details/` (`mod.rs` modal and tabs, `about.rs`, `settings.rs`), `channel_header.rs` (name click opens details; DM title too), `keys.rs` (Cmd+Shift+I), `section_menus.rs` (the header menu's Leave moves into details; the sidebar context menu stays), edit dialogs through `form_modal.rs`, scenes, tests `crates/app/tests/details.rs`.
Look: per the reference (580 wide; header title and buttons row with only working buttons, the bell disabled until T11a; tabs About, Members, Integrations, Settings; About field cards; Settings rows Channel name, Notifications (the three levels as radio rows) and Mute (switch), Leave channel, Archive channel for everyone in red; leave and archive confirms with Slack's copy; DM variant header with avatar and local time, no Settings tab).
Tests: `cmd_shift_i_opens_details`, `header_name_opens_details`, `edit_topic_saves`, `rename_shows_error_copy`, `settings_level_sets_channel_level`, `settings_mute_mutes`, `archive_confirm_archives`, `leave_private_confirms`.
Scenes: `details_about_light|dark`, `details_settings_light`, `details_dm_light`, `edit_topic_light`, `archive_confirm_light`.
Acceptance: tests green; critique passes.

## T9b app: Members and Integrations

Files: `crates/app/src/ui/details/members.rs`, `integrations.rs`, a people picker modal (`ui/add_people.rs`) using T4's people search, scenes, tests.
Look: per the reference (search row "Find people or agents" filtering through core, "Add people" row, member rows 60 with avatar 36, "…" on hover with Remove from channel when allowed; Integrations "Apps" list, read-only). Add people: picker with several people, invite on Add.
Tests: `members_tab_lists_and_filters`, `add_people_invites_selected`, `remove_from_channel_removes`, `integrations_lists_apps`.
Scenes: `details_members_light|dark`, `add_people_light`, `details_integrations_light`.
Acceptance: tests green; critique passes.

## T11a app: bell menu, DND menu, zzz badge

Files: `crates/app/src/ui/channel_header.rs` (bell button), new `ui/notify_menu.rs`, `workspace_menu.rs` (Pause notifications submenu, Resume notifications), `rail.rs` (zzz badge), the details header bell (enable it), scenes, tests `crates/app/tests/notify_menus.rs`.
Look: per the reference (bell menu 300 wide: "Notify you about…", All new posts, Just mentions, Mute and hide, More options with Temporarily mute 1 hour and Until tomorrow, and Edit default preferences; toast with Undo; Pause rows per D11; zzz badge 12 at the avatar's bottom right).
Tests: `bell_menu_sets_level`, `mute_and_hide_mutes`, `temporarily_mute_one_hour`, `pause_thirty_minutes_snoozes`, `resume_ends_snooze`, `badge_shows_while_paused`, `custom_opens_date_modal`.
Scenes: `bell_menu_light|dark`, `pause_menu_light|dark`, `rail_paused_light`.
Acceptance: tests green; critique passes; logs D13.

## T11b app: Preferences > Notifications and keyword highlight

Files: `crates/app/src/ui/prefs.rs` (left nav gains "Notifications"; split into `ui/prefs/` if needed), new `ui/prefs/notifications.rs`, message row drawing of keyword highlight spans (yellow highlight as the reference), scenes, tests.
Look: per the reference's build list: What to notify you about (three radios, D10), Channel keywords (comma separated, saves on Enter or blur), Notification schedule (Allow notifications Every day / Weekdays / Custom, start and end selects of half hours, custom day rows), Sound & appearance ("Mute all sounds from Slack").
Tests: `prefs_has_notifications_pane`, `level_radio_sets_global_level`, `keywords_save_on_enter`, `schedule_weekdays_saves`, `mute_sounds_toggle_saves`, `keyword_is_highlighted_in_row`.
Scenes: `prefs_notifications_light|dark`, `keyword_highlight_light`.
Acceptance: tests green; critique passes.

## T12 follow-ups #44, #45, #48

Files: forward modal and core `ForwardQuery` (#44: reset on open), app modal close focus (#45: share `schedule_modal`'s guard so closing status or forward under a pane view does not focus the hidden composer), pending files (#48: core exposes `completing`, the app disables Remove).
Tests: `forward_query_resets_on_open` (core), `closing_modal_under_pane_view_keeps_focus` (app), `remove_disabled_while_completing` (core).
Acceptance: tests green. Issues close at landing.

## Phase close (after review passes)

The landing implementer: rebase on main, `scripts/gate full`, scroll bench, fast-forward main, push main, then a close commit: README (features for phase 8, status "Phases 0 to 8"), `docs/review-later.md` "## Phase 8 live check" (numbered checks for Casper on a test channel or self DM), one `docs/decisions.md` line for the new web-only methods (`chat.command`, `client.appCommands`, edge `users/search` and `users/list`, `users.prefs.setNotifications`, `permissions.info`), delete this plan, close #44, #45, #46, #48, file new follow-ups, remove the worktree and branch, scratchpad shots. Watch CI on main with foreground `gh run view` calls.

## Open questions

None block the build: every choice is a default (Casper asked for defaults while away). For Casper at return: D4 (edge `users/list` next to the `users.list` ban), D6 (`/remind` through Slack's server rather than local `saved.add`), D10 (a third "Nothing" level Slack no longer shows). Lasting choices taken as defaults on his standing instruction, as phases 5 and 7 did: the web-only methods in D3, D4, D6, D9 (logged in decisions.md at close).

## Rulings and log

- Plan review (clean reviewer): 31 points, all folded in: HTML paste is in scope (Rune has `from_html`); sync flag; mute reuse and legacy unmute; prefs source order; trigger offsets; retry, schedule and New message send blocks; received rich_text kept; Settings notifications row; group mentions; slash thread and error rules; tests added; T2, T3, T10 split; D12 and parts of D3 and D5 dropped as Slack behaviour.
- T3a (d508264): bench p95 #firehose 1.01 ms, #design 0.37 ms. Known gaps carried: Cmd+Shift+F replaces the whole field (marks and pills lost); Enter in a list or quote adds a line (T3b list keys).
- T3a critique: majors (dark inline code colour, strip active tint) and pill ids shown instead of names go to one fix wave with the minors (code fill, quote colour, light composer fill, code block, two strip glyphs).
- T3b critique: major (link dialog 650 wide, z() applied twice) and minors fixed in d0e1203; code block text colour logged as a Rune limit.
- T5 critique (52c4603), minors for the review fix wave: m1 lock and @ icons not in the 20 glyph box, names 4 px left (autocomplete.rs:490, :496) (fixed in the T7 critique wave); m2 selected row fill covers the container ring (autocomplete.rs:352, :437-454) (fixed in the T7 critique wave); m3 emoji :name: may render bold, retake the emoji scene to confirm (autocomplete.rs:395).
- Disk: cargo clean of the workspace crates freed 27 GB before T4; do it again whenever free space is under 28 GB.

- T9a critique (16c13c5): majors (muted header label, Nothing level had no checked radio) and minors fixed in c195640 (BellChoice in core, three rows as the bell menu); DM About Topic row logged in review-later. Final close button position not re-shot; T9b renders details again.
- T9b critique (e40dabf): major (picker offers current members) plus minors (picker filtering in app, dropdown covers footer, local-only search, remove without confirm) go to one fix wave.
- T11a critique (b5ab74c): major (pause and temp mute rows carry an end time computed at publish, stale when idle) plus minors (radio vs check, temp-muted label unused, dead None branch) go to one fix wave; "Set a notification schedule" row goes into T11b; level row descriptions logged as a menu.rs limit.
- T11b critique (4ebdb9c): majors (off-grid time shows Midnight; schedule labels and options decided in app) plus minors go to one fix wave. "Any time" kept as a logged default (dnd_enabled false; Slack's current pane has no visible off).
- Review round 1 (f39aaf7, 6 areas): 5 majors (details confirm duplicates modal::dialog; dead Level::bell_label; dead Doc::plain_len; channel-level `nothing` drops mentions while the bell shows Just mentions; restore_focus gives focus to the composer under a stacked details modal) and minors. Every finding goes to the fix wave, so verify and judge are skipped; round 2 is one verifier. Follow-ups to file: modal scrim shell repeated in ~10 files; test files over 800 lines; late setSnooze after Resume; `@` trigger searching across 40 chars; scheduled list text for block-only messages (probe); broadcast ignored with pending files; header bell glyph does not show muted.
