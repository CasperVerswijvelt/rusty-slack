# People (piece 13)

Goal: open anyone's profile from where they show, see all of it, edit your own, find people and user groups, see who is in a mentioned group, and hear before sending that a mentioned person is not in the channel.

Out: photo upload, editing pronouns, start date or email, group edits, a download of all users (`users.list` is never called), member checks for group mentions, scheduled sends and message edits.

## State of main (05beb1a)

- Profile card: `ui/profile.rs` (popover, `open_profile(user_id, anchor)`), `core/src/profile.rs`, `core/src/sync/profile.rs`. Opens from message avatar and name, @mentions, People search results. Not from the member list or a DM header.
- No client method for `users.profile.get`, `team.profile.get`, `usergroups.users.list`. `users.profile.set` only for status (`methods/content.rs:14`, form body with a JSON string, live on real accounts).
- Groups: `Model.groups` from `usergroups.list(include_users)`. A group mention is plain text, raw without a label (`core/mrkdwn.rs:354`).
- Edge `users/search` (`edge_users_search`, slack-web-api.md:287) is in use by autocomplete and search, so the People view may use it.
- Membership: `details.facts[id].members` and `count`, `fetch_members` (`core/sync/details.rs:246`), edge fallback on Grid.
- Near 800 lines: core `source.rs` 784, `demo/slack/mod.rs` 750, `sync/command.rs` 711, `model/mod.rs` 703; app `richtext_edit.rs` 786, `intake.rs` 772, `composer.rs` 762, `state.rs` 723, `commands.rs` 691. New code goes in new files; split before adding.

## Documented API facts (docs.slack.dev, read 2026-12-24)

- `users.profile.get` GET/form, `user`; answer `profile{title, phone, email, pronouns, start_date, real_name, display_name, status_*, image_*, fields{<id>:{value, alt}}}`. `email` may be missing. `fields` may be null, an array when empty, or missing: accept all. Never send `include_labels` (heavily rate limited).
- `team.profile.get` form, `visibility=visible`; answer `profile{fields[{id, ordering, label, hint, type(date|link|long_text|options_list|tags|text|user), possible_values|null, options{is_scim,is_protected}, is_hidden, section_id}], sections[{id, label, order, is_hidden, section_type}]}`.
- `users.profile.set` POST, form `profile=<JSON>` with only the changed keys, or JSON. Keys used: `real_name` (max 50), `display_name` (max 80), `title`, `phone`; `fields{<id>:{value, alt}}` (text, link, alt 256; long_text 5000; options_list one of possible_values; date YYYY-MM-DD; user comma separated ids; tags array). Answer `{ok, profile}` complete. Errors: `reserved_name`, `name_not_allowed` (URL in name), `invalid_starts_with_at`, `username_same`, `not_admin`, `no_permission`, `permission_denied`, `cannot_update_admin_user`, `org_login_required`, `invalid_profile`, `profile_set_failed`, `partial_profile_set_failed`, `too_long`, `ratelimited`. 10 updates a minute.
- `usergroups.users.list` form, `usergroup`; answer `users[ids]`. Errors `no_such_subteam`, `plan_upgrade_required`.
- `conversations.members` `limit` default 100, at most 200 advised. `conversations.invite` `users` csv; errors `already_in_channel`, `cant_invite`, `user_is_restricted`, `no_permission`, `not_in_channel`, `is_archived`, `ura_max_channels`, `org_user_not_in_team`.

## Defaults (rulings)

1. The card stays as the first step and gets "View full profile". The full profile is an in-window dialog, not Slack's right pane: it works from every view and leaves the thread pane alone. Cost to change: the body is one function, a pane would host it.
2. A member row click closes the details dialog and opens the full profile (Slack does the same), so dialogs never stack. DM header: the avatar opens the card, the name keeps opening details, whose About tab gets "View full profile". A group DM header stays as it is.
3. Email, phone, pronouns and custom fields are held in memory only, for the workspace's signed-in run, never in SQLite. Their types have a hand-written `Debug` that shows no value. Errors and toasts never carry them.
4. The profile is refetched on each opening when older than 60 s; the last known one shows meanwhile. Team field definitions load once per run and workspace. When either call fails, what is known still shows, with one plain error line and Try again.
5. Own standard fields (full name, display name, title, phone) save on real accounts: body and answer are documented and the app already sends this method for status. Slack may refuse a member: the dialog then says so and keeps the typed text. Not optimistic: the dialog waits, and takes the values of the answer. If the answer lacks a change that was sent, it says Slack did not take it.
6. Custom fields: shown on real accounts, edited only in the demo, behind `PROFILE_FIELDS_AVAILABLE: bool = false` (as `VIDEO_CLIPS_AVAILABLE`): the docs do not say whether a partial `fields` map leaves the others alone. Off: they show in the edit dialog disabled with a line saying they can be changed in Slack. Editable types: text, long_text, link, date, options_list. `user` and `tags`, `is_scim` and `is_protected` are read only.
7. People view: main-pane view "People" with tabs "People" and "User groups" and a find field. Entry: a row in the sidebar's top group after the others, and Cmd+Shift+E. No query: people this app has cached (no bots, no deactivated), by name, with the line "People you have come across. Search to find anyone in <workspace>." With a query: local matches at once, then edge `users/search` merged in after a short debounce, one page of results; if the server call fails, local matches and a line saying only known people are shown.
8. Member check: known data only decides. A user mention in a channel or private channel box asks core to load the member list, only when the count is known and at most 500 (at most 5 list calls), and the list is missing or older than 5 minutes. On send, with a complete fresh list, a dialog asks; else the message goes at once. Never waits. Skips: you, bots, deactivated users, DMs and group DMs, larger or unknown channels, slash commands, scheduled sends, edits.
9. Dialog: "Invite and send" (disabled with a reason when you may not invite), "Send anyway", Cancel. The invite goes out only on that click; the message follows once Slack accepted it. A refused invite shows its reason and the message stays unsent, "Send anyway" still works. When the message also needs the @channel question, that one comes first.
10. Group dialog: name, @handle, description, member count, members; a member row closes it and opens the full profile. Members from `Model.groups`, refreshed by `usergroups.users.list` on opening. Missing names load as in the Members tab.

"Decide yourself": spacing, icons from the existing set, exact copy in the app's plain tone, test file names.

## Tasks

Lane A in worktree `people`, lane B in worktree `people-b` (branch `people-b` from `people`), merged into `people` before T5. Commit per task.

### T1 (A) API and demo source for profiles done
Files: `slack-api/src/methods/profile.rs`, `types/profile_full.rs`, `core/src/source/people.rs` (supertrait `PeopleSource` with default bodies `Error::Unsupported`; same shape as `source/apps.rs` on branch `issues-4`), client and session impls, `core/src/demo/slack/people.rs`, `demo/people.rs`.
- `profile_get(&self, user: &str) -> Result<FullProfile>`; `team_profile(&self) -> Result<TeamProfile>`; `profile_set(&self, change: &ProfileChange) -> Result<FullProfile>`; `usergroup_users(&self, id: &str) -> Result<Vec<String>>`.
- `ProfileChange { real_name, display_name, title, phone: Option<String>, fields: BTreeMap<String, FieldValue> }`, serialises changed keys only.
- Demo: every demo person has invented title, email `@example.com`, phone from a fictional range (`+1 555 0100` to `0199`); fields: Department (options), Start date, Manager (user), Website (link), one long text; `profile_set` changes demo state and answers it. At least two user groups with members, one mentioned in a demo message.
- Tests (mock server): request bodies; `fields` null, `[]`, map; missing email; unknown field type kept as text; each error becomes its code; `debug_shows_no_private_value`.
- Accept: tests green, no private value in any `Debug` or `Error`.

### T2 (A) Core: full profile and edit done
Files: `core/src/profile/full.rs`, `profile/edit.rs`, `sync/profile_full.rs`; commands `OpenFullProfile{user_id}`, `CloseFullProfile`, `SaveProfile(ProfileEdit)`.
- `FullProfileView { user_id, name, real_name, display_name, title, pronouns, avatar, status, presence, local_time_label, is_self, is_bot, deleted, dm_available, contact: {email, phone}, fields: Vec<FieldView{label, kind, text, link, people}>, load: Loading|Ready|Error, }` in the order of sections and `ordering`, empty and hidden fields left out.
- Edit: `edit_form(&self) -> EditForm`, `check(&EditForm) -> Vec<(FieldId, String)>` (limits, no name of only spaces, no `@` start, no URL in a name), `diff` -> `ProfileChange` with changed keys only, save state `Idle|Saving|Failed(words)|Saved`. A saved answer updates the user record (name, title) through the user store and never writes contact data.
- `profile_fields_available(demo: bool) -> bool`.
- Tests: stale answer for a person no longer open is ignored; workspace switch drops everything; failed refresh keeps the old data; nothing private in the store after open and save (read the SQLite file bytes); diff sends only changes and an empty string to clear; no change sends nothing; refused save keeps the form; an answer without the change says so; double Save sends once; custom field change on a real account is never sent.

### T3 (A) App: full profile, edit dialog, entry points (viewing done, edit dialog open)
Files: `ui/profile/` (card, `full.rs`, `edit.rs`), `ui/details/members.rs`, `ui/channel_header.rs`, `ui/details/` About.
- User goal: click a person anywhere, see how to reach them, copy it, message them. Actions: Message (or Edit profile on yourself, plus Set a status), Copy email, Copy phone, Copy name, Copy member ID, link fields open in the browser, email opens nothing by itself. Copy gives the app's usual toast.
- States: loading (skeleton or the app's loading line; known name, photo and title at once), ready, partly failed, long values wrap, scrolled, saving, refused. Motion: dialog and `fade_through` as docs/motion.md; swap between view and edit in the same panel fades through while it resizes. Esc in edit returns to view, a changed form is not lost by an outside click.
- Shared components: `modal::layer`, `pick_list`, `switcher`, the app's text field, menu for options.
- Tests: opens from member row (details gone), DM avatar, card; copy puts the right text on the clipboard; edit saves and shows the new name; refused save keeps text; Tab order and Esc; disabled custom field cannot be focused; scenes light and dark, narrow window.

### T4 (B, after T6) Group mentions and the group dialog done
Files: `core/src/mrkdwn.rs` and the rich text path, `core/src/link_route.rs`, `core/src/groups.rs`, `sync/groups.rs`, `ui/group.rs`.
- `<!subteam^S1|@eng>`, `<!subteam^S1>` and the `usergroup` block element draw as a mention `@handle` (from the loaded groups, else the label, else "@group"), clickable (`slack-group:` route), your own group highlighted as a mention of you. Search results, threads and pins get the same.
- `GroupView { id, name, handle, description, count, members: Vec<PersonRow>, load }`; `OpenGroup{id}`, `CloseGroup`. A deleted or unknown group says so. T4 adds `usergroup_users` only if T1 is not merged yet: merge `people` first.
- Tests: each token form; handle change redraws; a mention in code stays text; unknown group; member list refresh failing keeps the known one; click opens the dialog; click a member opens the profile.

### T5 (A, after merging B) People view done
Files: `core/src/views/data.rs`, `build.rs`, `state.rs`, `sync/people.rs`, `core/src/people_view.rs`, `ui/views/people.rs`, `core/src/shortcuts/table.rs`, sidebar top row.
- Find is debounced, an older answer never replaces a newer one, matches rank as autocomplete does. Up, Down and Enter work from the find field. Rows: photo, presence, name, display name, title. Click opens the full profile, or the group dialog. History back and forward restore the view.
- Tests: local first then server without duplicates; bots and deactivated left out; stale answer dropped; failing server; empty result; `users.list` never called; shortcut table; Cmd+Shift+E opens and focuses the find field; groups tab and "no user groups" state.

### T6 (B, first) Member check before sending (done)
Files: `core/src/absent.rs`, `core/src/sync/absent.rs`, `ui/absent_confirm.rs`, `ui/commands.rs`.
- `absent_ask(&self, conversation, doc) -> Option<Absent{people, can_invite}>`; `Command::CheckMembers{conversation}`; `Command::InviteAbsent{conversation, users}` with state `Idle|Inviting|Failed(words)|Done`. Membership events keep the list right; a joined person is no longer asked about.
- Tests: unknown, stale, too large or partial list sends at once; no list call without a mention, above 500, or again within 5 minutes; DM, bot, self, deactivated skipped; two people named; invite only on click; refused invite keeps the message; sent exactly once on each path; order with the @channel question; thread reply asks too; leaving the channel while inviting sends nothing.

### T7 Close
README features, docs/live-testing.md (live checks and probes: `users.profile.get` field shapes, `team.profile.get`, partial `fields` on `users.profile.set`, member permission to set title, `usergroups.*` items), docs/reference/slack-web-api.md, docs/decisions.md, delete this plan, land.

## Rulings after the plan review (these win over the text above)

General
- Loading state: `Loadable<T>` (`core/src/details/mod.rs:23`). Rows of people: `MemberRow`, with a list-of-ids builder extracted from `person_rows`; no `PersonRow`. New dialogs get an entry in `MODAL_KINDS` (`app/ui/commands.rs:8`) before `details_confirm`.
- `Debug` shows no value in any type holding private data, also `ProfileEdit`, `EditForm`, `FieldView`, `ProfileChange`, and where they sit in `Command` and view state.
- Replies of the profile calls are read as `Value` and picked leniently: a type error must not quote a value into `Error::Decode`.
- Card or full: messages, mentions, search results and the DM avatar open the card. Rows inside a dialog and in the People view open the full profile.
- Supertrait `PeopleSource` stays (source.rs has no room; every fake gets `impl PeopleSource for X {}`). `issues-4` lands a similar split; its merge is ours to resolve.

T2, T3
- "Slack did not take it": compare trimmed and HTML-unescaped, and say it only when the answer still holds the old value. An answer that never came (`Error::may_have_run`) refetches the profile first, then judges.
- `OpenDm` closes the full profile. Deactivated: no Message (disabled). Bots and Slackbot: from cached data.
- Outside click on a changed form does nothing; Esc goes back to the view and drops the changes. A live `user_change` updates the view, never an open form.
- `ChannelHeader` gets the DM peer's id (`core/src/header.rs`). Copies use `copy_confirmed` (`app/ui/message_actions.rs:332`).
- Custom field editing stays in, small: one text input for text, long_text, link and date, one menu for options_list.

T4 (runs in lane B after T6 and after merging T2)
- `usergroup_users` is called on opening only when the group came without users or with fewer than its count.
- Names: at most 50 unknown members are looked up per opening; the others load as their rows come into view if the Members tab has such a path, else on "Show more".
- `groups_gen` joins `RowKey` (`model/view.rs:42`) and the views' `BuildKey` (`views/state.rs:113`). `NameLookup`/`Names` get the groups. Also touched: `notify.rs:179`, `saved.rs:56` and `:429`, `a11y.rs:123`, `app/ui/inline.rs:207`, `is_mention_link`, `app/ui/links.rs`, `slack-api/src/types/elements.rs:442` (app block text).

T5
- Local matching through `match_people` and `load_known`, the server part as `search_people` does it (own sequence and slot, not `AutocompleteSearch`), debounce 200 ms in core like `sync/options.rs:36`. Virtual list, no fetch per person. Also: `nav.rs:33`, `sync/views.rs::start`, `core/tests/views/switching.rs`, `app/ui/views/mod.rs`, `sidebar.rs`.

T6
- One "already answered" token covers the @channel question and this one, each asked at most once per send. Files also: `broadcast_confirm.rs`, `intake.rs` (closes the dialog when its box goes), `state.rs`.
- Loads ids only through `fetch_members` (not `show_members`: no `users.info` per member), with a page cap (5) also for the Grid fallback, `limit=200`. `Facts` gets when it was loaded and whether it is complete. "Count known" is 1 to 500 (0 is unknown).
- A load is dropped when membership changed meanwhile; a reconnect marks lists stale.
- Cancel or Esc while inviting closes the dialog: the invite may still land, the message is not sent. After the invite it sends only if the same box still holds the same document.
- One invite call for all named people; `already_in_channel` counts as success. The invite call and its error words are shared with Add people (`sync/details.rs:506`). May invite: `rights().invite`.
- Files and recordings with a mention ask too; `/me` does not. The dialog extends `modal::dialog_with` with an optional third button. Finding mentions reuses the traversal in `send_check.rs`.
