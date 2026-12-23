# App actions and dialogs (#103)

User goal: use the buttons, menus and pickers an app puts under its message, and fill in the dialog it opens.

Branch `app-actions`, cut from `after-beta3`. The feature session lands it, not the agents. This file is deleted at close.
Request shapes: `docs/reference/slack-web-api.md`, "App actions and dialogs" (assumptions L1 to L17). That section wins over this plan on field names.

## Scope

In: every interactive element on ordinary messages in the channel list and the thread pane, in the message's own blocks, in attachment blocks and in the older attachment `actions`; the `views.*` calls and events; the dialog's view data and logic in `slack-core`; a mockup of the dialog; the live check steps.

Out: drawing the dialog on this branch (waits for Casper's approval of the mockup); old `dialog.*`; `workflow_button`, `feedback_buttons`, `icon_button`, `file_input` and `rich_text_input` (drawn disabled as today, a dialog that needs one says so); controls in Later, Activity, search results and forwarded quotes (disabled as today); App Home; slack-live changes (a rebuild costs a Keychain prompt).

## Rules for every task

- One switch: `pub const APP_ACTIONS_AVAILABLE: bool = false` in `slack-core`. `Source` gets `fn app_actions(&self) -> bool { APP_ACTIONS_AVAILABLE }`; the demo source returns true. Nothing else reads the constant. Off: every control that is disabled today stays disabled, no new call is sent, `view_*` events are ignored. The ephemeral button press that works today keeps working either way.
- Never repeated automatically: every action, submit and close call goes out once, also after a rate limit (as slack-live does: no retry wait). Suggestion lookups and `views.get` are reads and may use the normal client.
- Not stored: view ids, `client_token`, trigger ids, dialog state, picks not yet sent. None in a log or an error text either; log only method name and Slack's error code.
- Option objects and elements are echoed exactly as received (raw JSON), with only the documented selection key added.
- No logic in `crates/app`. Files under 800 lines. Fixtures use invented names and ids.

## Decisions taken (defaults)

1. While one action of a message is in flight, all controls of that message are disabled. Cost to change: one condition.
2. States: `Busy` from press until the reply; `Done` on ok (a menu or picker keeps the new choice, a button is usable again, a message edit replaces everything); `Failed` puts the earlier choice back and toasts. Texts: "The app didn't respond" on an error reply, "No answer yet. The app may still have run this" on a timeout or lost connection. The app offers no retry button.
3. `confirm`: the existing confirm dialog, before the call, with the app's title, text and button labels, danger style when asked. Cancel sends nothing and restores the choice.
4. A link button only opens its link, as today (L17).
5. Multi selects and checkboxes: a checkbox sends at each toggle; a multi select sends once when its popover closes with a changed choice, not at each pick (Slack documents one per pick; fewer app runs). Alt: per pick.
6. `state` holds every stateful element of the same message (L4), current choices included. Buttons and overflow have no entry.
7. No `thread_ts` in the container (L2). `app_id` is sent when known (L14).
8. `service_id` is the attachment's own `bot_id`, else the message's. `service_team_id` is `bot_profile.team_id`, else the signed-in team. Neither bot id: disabled.
9. The press carries the element it was drawn from. If the message changed since and that element is gone or different, nothing is sent and the row redraws.
10. Users, conversations and channels menus search what the app already has (local cache plus the existing remote search). `filter` (include, exclude bots and external) is honoured where the data is known.
11. A dialog opens only for a `client_token` this client sent in the last 10 s, or the event's own `timeout_range`. Stack on `previous_view_id`, at most 3 deep.
12. Dates and times show in the app's own format; the wire format is `YYYY-MM-DD`, `HH:mm` and unix seconds, in the user's local zone.

## Tasks

Order: T1, T2, T3, then T4 and T6 in parallel (own worktrees), T5a, T5b, T7, T8. One review of the whole branch in separate areas, then T9.

### T1 Protocol reference. Model: opus
- [x] The section in `slack-web-api.md`.

### T2 Parse and keep every element. Model: opus
- [x] Done. `slack-api` `types/elements.rs`, `slack-store` `elements.rs`, core `sync/element_records.rs`.
Files: `crates/slack-api/src/types/{blocks,attachments}.rs`, `crates/store/src/{content,records,schema}.rs`, `crates/core/src/sync/content_records.rs`, `crates/core/src/rows/content.rs` (compile fixes only).
Interface: `Element` covers button, the five single selects, the five multi selects, overflow, datepicker, timepicker, datetimepicker, checkboxes, radio_buttons. Each keeps `action_id`, `block_id` of its block (sections with an accessory too), initial choice, options and option groups with descriptions, `placeholder`, `confirm`, `min_query_length`, `max_selected_items`, `filter`, and `raw` (the JSON as received). Legacy attachment `actions` parse to the same view of a control with `callback_id`, `attachment_id`, `name`, `type`, `value`, `data_source`, `confirm`, raw kept. Records keep what is needed after a restart: raw element, attachment `bot_id`, `app_id`, `callback_id`, and the message's bot team id. Cache version raised, old cache refetched the way the repo does it.
Tests: each element type parses from a fixture with its initial choice; option groups keep their order and headings; a rich_text option label survives; an unknown element stays `Unsupported` with its label; a record round-trips raw unchanged; a legacy select with `data_source` parses; the old cache is dropped, not misread.

### T3 Calls and events. Model: opus
- [x] T3a: action and suggestion calls, `press_button` replaced.
- [x] T3b: `views.*` calls, dialog types and events. `types/dialog.rs`, `methods/dialogs.rs`.
Files: new `crates/slack-api/src/methods/apps.rs`, new `crates/slack-api/src/types/{apps,views}.rs`, `crates/slack-api/src/gateway/events.rs`, tests in new `crates/slack-api/tests/apps.rs`, fixtures. `press_button` and `ButtonPress` are replaced by the general call, ephemeral callers moved over with an unchanged request.
Interface: `block_action(&BlockAction)`, `block_suggestions(..) -> Vec<OptionGroup>`, `attachment_action(..)`, `attachment_suggestions(..)`, `view_get(id) -> View`, `view_submit(..) -> SubmitReply { Close, Clear, Update(View), Push(View), Errors(map) }`, `view_close(..)`; `Container::{Message, Attachment, View}`; `View` with blocks, input blocks and input elements (plain text, number, email, url and every T2 element), limits and flags; `Event::{ViewOpened, ViewUpdated}`.
Tests (mock server): each request's exact form for each container and call; a 429 with `Retry-After: 1` gives one request only, for action, submit and close; `Debug` and error text carry no token, client token or state; each submit reply; both events; an event with a missing view falls back to its id.

### T4 Message actions in core and demo. Model: opus
- [x] T4a: choices, view data and builders in core `interact/`, nothing sent yet.
- [x] T4b: sending and state for ordinary messages. `interact/uses.rs`, `sync/interact.rs`.
- [x] T4c: option search, demo. `interact/{menu,options}.rs`, `model/menu.rs`, `sync/options.rs`, `demo/apps.rs`.
Files: new `crates/core/src/interact/{mod,control,action,options}.rs`, new `crates/core/src/sync/interact.rs`, `rows.rs`, `rows/content.rs`, `source.rs`, `sync/command.rs`, `sync/slash.rs` (share code), new `crates/core/src/demo/apps.rs`, `demo/slack/mod.rs`.
Interface: `ControlId` (conversation, ts, attachment, block, action), `Choice { Press, Option, Options, User(s), Conversation(s), Channel(s), Date, Time, DateTime, Text }`, view data `Control { id, kind, label, selected, options, confirm, state: Idle|Busy|Failed, enabled }`; `Command::{UseControl { id, rev, choice }, SearchControlOptions { id, query }}`; option rows ready to draw. Pure builders `action_json(element, choice)` and `state_values(elements, choices)` used by messages and dialogs alike. A `RowKey` part so a busy row redraws, only that row.
Demo: a channel with one message per control family, block and legacy, and one that fails, one that never answers, one with confirm. A press edits the message to say what was chosen.
Tests: action JSON for every element and choice; cleared choices; state values; switch off keeps controls disabled and sends nothing; one call per press, also after an error; double press sends one; failed restores the earlier choice; timeout text; a changed message drops the press; ephemeral press unchanged; option search: groups, filter, `min_query_length`, a late answer for an old query is dropped.

### T5a Menus, buttons, overflow, confirm in the app
- [x] T5a1: `ui/controls/`, buttons, overflow, single selects with own options, confirm.
- [x] T5a2: searchable and multi popover.
Files: `crates/app/src/ui/blocks.rs` (split: new `ui/controls/` module), menu and popover code. Reuse `menu.rs`, `add_people.rs` and `forward.rs` list looks, `modal::dialog`, `modal::button`.
What the user sees: buttons in the approved look, live; a select opens a list under it, with a search field for external, user, conversation and channel menus, loading, empty and failed lines; a multi select shows its picks and closes on Escape or a click outside; overflow items act; confirm asks first. Keyboard: Tab, Space or Return, arrows, Escape.

### T5b Pickers, checkboxes, radios in the app
- [x] Done. `controls/choices.rs`, `controls/picker.rs`, shared `ui/checkbox.rs`.

Files: `crates/app/src/ui/controls/`. Reuse the schedule dialog's date and time menus and the drawn checkbox (made shared, not copied). Radio: rune-kit or drawn like the checkbox.
Motion for both: only existing tokens and patterns of `docs/motion.md`. States: idle, hover, focus, open, busy, disabled, long labels, narrow thread pane.
Tests: only the multi-step path (open, pick, confirm, one command sent; cancel sends none).

### T6 Dialog logic in core. Model: opus
- [x] Done. Core `dialogs/`, nothing sent yet.
Files: new `crates/core/src/dialogs/{mod,view_data,input,validate,stack}.rs`. Worktree `app-dialogs`, branch `app-dialogs` from T3.
Interface: pure state `Dialogs` with `opened`, `updated`, `input(block, action, Choice)`, `submit() -> Result<Submission, FieldErrors>`, `submitted(SubmitReply)`, `failed`, `close(all: bool)`; view data `DialogView { title, submit, close, app name and icon, rows, errors, phase: Loading|Ready|Submitting|Failed(text), depth }`. An update keeps what the user typed where block id and action id still match (as Slack documents), else takes the new initial value.
Tests: view to rows; required, optional, min and max length, number, email, url checks with texts; errors from the app land on their field, one for an unknown block shows on top; push, update, clear, close at each depth; 4th push refused; an unknown token opens nothing; an expired one opens nothing; a second submit while submitting is ignored; an app that fails to answer keeps the input; unsupported required input blocks submit and says so; nothing in `Debug` output shows typed text.

### T7 Dialog wiring in core and demo. Model: opus
- [x] Done. `sync/dialogs.rs`, `model/dialog.rs`, `demo/dialogs.rs`; sends moved to `sync/outgoing.rs`.

Files: `crates/core/src/sync/dialogs.rs`, `realtime.rs`, `source.rs`, `sync/command.rs`, demo. Commands for input, submit, close, in-dialog actions (container `view`) and suggestions; client tokens recorded at each press and slash command; events and replies fed to `Dialogs`; the demo opens each mockup state. Merged into `app-actions`. `slack-core` publishes the view data; the app does not draw it yet.
Tests: press, `view_opened`, submit, errors, submit again, closed; switch off ignores events; nothing written to the store.

### T8 Dialog mockup, not landed
Branch `app-dialogs-mockup` from `app-actions`. The dialog drawn on the real UI with the existing modal shell, form controls, T5 controls and tokens, demo only. Shots at 2x, light and dark: form (text, long text, select, date, checkboxes), field errors, submitting, loading, app failed to answer. Page in the scratchpad's `dialogs/`.

### T9 Close
Live check steps in `docs/live-testing.md` Part A, one per assumption L1 to L17; `docs/decisions.md` line replaced; `docs/review-later.md` lines for the defaults above; README says nothing new works until the switch is on; plan deleted.

## Before the switch goes on

The live check passes, and the dialog screen is approved and landed: with actions on and no dialog screen, a press or slash command that opens a dialog would show nothing, and the app would wait on a form nobody sees. So the screen (T8) lands before `APP_ACTIONS_AVAILABLE` turns true.

## Open for Casper

- The dialog's look (T8).
- The live check, he picks and presses.

## Preflight rulings (these win over the text above)

General
- R1 `Choice::Option(s)` carries keys of options held in core (plus the query revision), never raw JSON or an app's value.
- R2 Element JSON is built from the reference's table: the listed fields only, plus the selection key. Option objects are the one thing echoed verbatim.
- R3 Stored messages have no `rev`: core compares the element's raw JSON at send time, after any confirm.
- R4 A held choice lives in memory by conversation and ts, dropped when that message's blocks change, not on a refetch with equal blocks.
- R5 `ControlId` of a legacy action: attachment id plus the action's `id`, else its position.
- R6 Controls act only in the channel list and thread pane, through a row context flag. Unreads, Threads, Later, Activity, search: disabled.
- R7 "May have run": timeout, lost connection after sending, 5xx, undecodable reply. "The app didn't respond": Slack error codes, 429, connect failure. `InvalidAuth` keeps `write_failed`.
- R8 `function_execution_id` is parsed and sent when present. `input` blocks in messages are not drawn, as today.
- R9 After ok, a button, overflow item or button-like legacy action stays busy until the message edit or 5 s, as ephemerals do. Checkboxes, radios, selects and pickers are free on ok. No `Failed` state: the choice goes back and a toast shows.
- R10 Clear is offered only on optional dialog fields. Pickers accept any date, past too, and typed times: own helpers, not the schedule limits.
- R11 Debug of `Choice::Text`, search queries and dialog input is redacted, also inside `Command`.
- R12 No raw is stored for a link button, and the `t` parameter is stripped from every option and control URL before storing (as `content_records.rs` does).
- R13 Client tokens: `web-<unix ms>`, unique, per workspace, single use, recorded right before the request leaves. Valid for the event's `timeout_range`, capped at 10 s. Checked before any `views.get`. `view_updated` only for a view already in the stack.
- R14 The live check runs in a local build with the constant flipped, not committed, and prefers an app we own. It is split: messages now (L1 to L8, L14, L17), dialogs once the screen has landed (L9 to L13, L15, L16).
- R15 The demo leaves out the button that opens a dialog on this branch. It comes with the dialog screen.

Code
- T2: split `api/types.rs` (793 lines) first. Also `sync/users.rs`, `store/src/lib.rs`, `realtime_messages.rs` (`on_changed` copies fields), `demo/links.rs`, `demo/slack/convert.rs`.
- T3: `client.rs` needs one no-retry call that keeps the body on `ok:false` (submit errors are in it). `View` keeps `rich_text` blocks in order (`parse_blocks` skips them). The trait is `SlackSource`; `press_button` also sits in `source/{client,session}.rs`, the demo and `tests/pins_support/mod.rs`. Ephemeral presses lose the 429 retry too.
- T4: invalidate the row by ts as `Messages::update` does, no `RowKey` part. Also `model/view.rs`, `sync/serve.rs` (781 lines, mind the limit).
- T5: generalise `modal::dialog` (labels, keys and callbacks are fixed) for an app's confirm. `menu.rs` has no search and closes on each pick: a new popover for searchable and multi menus.

Split and order: T2, T3a (action and suggestion calls, `press_button` move), T3b (views, replies, events), T4a (pure `interact` types and builders), then T4b (sending, state, switch) and T6 (dialogs, own worktree) in parallel, T4c (option search, demo), T5a1 (module split, buttons, overflow, static select, confirm), T5a2 (searchable and multi popover), T5b, T7, T8. Review, T9.

## Rulings and log

- T2: one shape for block and legacy controls: `ControlInfo.legacy` set means a legacy action. `SelectElement` covers all ten menus and the legacy one (`multi`, `source`).
- T2: `block_id` lives on each control (`ControlInfo`), no longer on `Block::Actions`.
- T2: `raw` is the element as received, without `block_id`. Options carry their own `raw` to echo.
- T2: the bot's team and `function_execution_id` are kept in `BotRecord`, so there is no new column.
- T2: a `rich_text` option label now shows as plain text; such options were skipped before.
- T2: legacy controls are drawn as today (`ControlKind::Unsupported`), a legacy link button too, until T4.
- T2: a control in a forwarded quote (`message_blocks`) keeps its raw too, unused.
- T3a: "may have run" (R7) is `slack_api::Error::may_have_run()`. A 4xx other than 429 counts as "did not run".
- T3a: `Client::send_once` is the no-retry path. Its `Reply` keeps the body on `ok:false`, T3b reads submit errors there. Suggestions use the normal client.
- T3a: a reply of the wrong shape gives a fixed error text, since serde's quotes the reply.
- T3a: a suggestion reply without options reads as an empty list.
- T3b: field errors win over everything else in a submit reply. An unknown `response_action`, or an `update` or `push` without a readable view, is a `Decode` error, so the dialog and its input stay.
- T3b: an input without `block_id` or `action_id`, and a button or overflow as input, is `InputElement::Unsupported`; `InputBlock` keeps its label and `optional`.
- T3b: in both events the nested view's fields win over the event's. `view_id` falls back to the view's or event's `id`.
- T3b: `Debug` of a view, submit, close, reply and event shows structure only, no ids or texts. `private_metadata`, `callback_id`, `hash`, `state` are not read.
- T3b: `_x_reason` is not sent, as in T3a. `dispatch_action_config` of a text input is not read yet: T7 needs it to know when typing is sent.
- T4a: public types are reached as `slack_core::interact::...`: `Choice` is taken at the crate root. `allow(dead_code)` on the module goes once T4b and T6 use it.
- T4a: `Choice` has list variants only (`Options`, `Users`, ...); a single menu takes exactly one entry. An `OptionKey` is a position: own, initial, or search number plus index.
- T4a: `Choice` prints only its kind in Debug, not just for text (R11).
- T4a: an overflow item with a `url` sends nothing, as a link button (decision 4).
- T4a: an attachment's bot gets the message's `app_id` only when it is the same bot. Controls of forwarded attachments have no app.
- T4a: a legacy action without `callback_id`, and clearing a legacy menu, send nothing: neither shape is known.
- T4a: a held option that is gone makes the whole state `None`, so nothing is sent. A repeated block id in two attachments: the entry of the used control's attachment counts.
- T4a: a button's action also copies `third_party_auth`, as in the captures. The table leaves it out.
- T4a: a time a clock change skips is an error, one that comes twice is the earlier.
- T6: `input` and `action` take a `ControlId` (with the view id), so input for a replaced view is dropped. `submit` and `close` take the client token and give the call to send.
- T6: an update finds a chosen option again by its value, not its position; an option that is gone is dropped. Needs `interact/carry.rs`.
- T6: a `view_updated` during a submit wins over the view of an `update` answer. Close, clear, push and errors still count.
- T6: a dialog without `previous_view_id` goes on top of an open one, so typed input stays. One over a dialog that is closed by now does not open.
- T6: closing a whole stack tells the app when any dialog in it has `notify_on_close`.
- T6: `submit_disabled` holds until a first input is filled in (documented). No submit button without a `submit` label and without input blocks.
- T6: T7 still has to store found options of an external menu in the dialog (`Held.found`), and to give the app's name (`unknown_app`, `app_known`).
- T4b: `Command::UseControl { id, stamp, choice }`. `Stamp` is a hash of the element's raw JSON, on each `Control`.
- T4b: `ControlRow.control` is the full `Control`; the fields beside it keep today's look until T5 drops them. The app shows no new live control yet, the demo neither.
- T4b: an ephemeral's buttons still go by `ControlRow.press`; their `control` is disabled.
- T4b: a choice the control already has sends nothing (order ignored), so a double command after the answer is no second call. This also covers decision 5's "changed choice".
- T4b: a held choice goes when the message's blocks or those of an app attachment change, not on a new text alone. Any change of text, blocks or attachments ends a button's wait.
- T4b: ephemeral presses share the send and R7's failure texts: a timeout there now says "No answer yet" too.
- T4b: an ordinary message without `app_id` goes without it unless the bot is known already: no `bots.info` first.
- T4b: `bot_user_id` of a legacy action is the message's author when that is the bot's user.
- T4b: sent tokens are in `Uses::tokens` with their time, kept 10 s. Slash command tokens are not in it yet (T7).
- T4b: a legacy action without `callback_id` is disabled.
- T4c: one menu is open at a time: `ViewState::control_menu`. `SearchControlOptions` opens it, `CloseControlMenu` or a use closes it, and so does a change of its control.
- T4c: the picks of an open multi menu live in core (`ToggleControlOption`). The UI sends `OpenMenu.choice` once on close, when `changed` (decision 5).
- T4c: a closed menu keeps its options until the next one opens, so `UseControl` may follow the close.
- T4c: an option a later search finds again gets the key it has as choice or pick: same `value` or same raw JSON.
- T4c: typing rests 200 ms before a search. The empty query of an opening menu goes at once.
- T4c: a users menu offers you, but no bots or closed accounts. People come from the cache, then from edge `users/search`.
- T4c: a conversations menu lists conversations that exist, no people without a DM. `exclude_external` is not applied: core does not know which are shared.
- T4c: channels come from the public channel list the browser loads, once per run. Lists show 50 rows of each source at most.
- T4c: the menu of a dialog needs only its target: `Model::menu_target` and `menu_stands` answer `None` for `Place::View` until T7.
- T4c: demo `#app-controls` (`CDEMOAPP`). The app's edit keeps the choice as the element's initial one and ends with a line that says what was chosen. The #links alert answers the same way.
- T5a1: controls not live yet (searched and multi menus, pickers, checkboxes, radios) keep `ControlRow.label` and `.kind`: the seam is `Drawn::Later` in `ui/controls/mod.rs`.
- T5a1: a confirm without a title says "Are you sure?". Picking the option a select already has asks and sends nothing.
- T5a1: button and select labels are cut at 240 pt, a select's menu is 260 pt wide and 320 pt tall at most.
- T5a2: `ui/controls/popover.rs`, opened by `open_control_popover(owner, anchor, control, tx)`; a dialog passes no owner. `ui/pick_list.rs` holds the row, mark and chip shared with forward and add people.
- T5a2: a popover whose message goes, or whose control changes, closes without sending, as does a channel switch. Picking the chosen row of a menu of one sends nothing.
- T5a2: a multi menu sends what core's view holds when it closes, so a pick not yet echoed by core would be left out.
- T7: `ViewState::dialog`. Commands `SetDialogText`, `EnterDialogText`, `SubmitDialog { key }`, `CloseDialog { key, all }`; controls and menus of a dialog take the commands of messages. The key keeps a late click from reaching a dialog that came on top.
- T7: `Uses::tokens` is the one list: presses, slash commands, and the actions, submit and close of dialogs. Nothing is kept while the switch is off, and a slash command then still sends a UUID.
- T7: without `dispatch_action_config` a text input with `dispatch_action` goes on Enter. The docs give no default.
- T7: text sent on each character rests 200 ms first, as a menu search does. Enter sends at once and drops that wait. `TextField::enter_sends` tells the UI when Enter does this.
- T7: a button in a dialog is busy until the app updates or opens a dialog, 5 s pass, or the call fails. Only that button waits. A failed action keeps the choice (R9 puts it back in messages): it is part of the form.
- T7: a failed submit shows R7's texts in the dialog (`Phase::Failed`), a failed load "This form could not be loaded.", with no toast.
- T7: the last pick of a multi menu can go in a required field too; the submit then refuses.
- T7: an ended session and a sign-out drop the dialogs. A failed `views.close` shows nothing.
- T7: demo dialogs open with `RUSTY_SLACK_DEMO_OPEN=dialog-form`, `dialog-errors`, `dialog-submitting`, `dialog-loading` or `dialog-failed`. In the form the room Harbour is taken, the others are free.
- T5b: core sends a multi menu's picks itself (`CloseControlMenu { send, confirmed }`), so a pick made just before the close is not lost; replaces the T4c and T5a2 lines on `OpenMenu.choice`. With a confirm, core keeps the menu open and sets `OpenMenu::asking`: the app asks only then.
- T5b: a date or time is sent at the pick (or Enter), a date-time at "Set" or Enter. An unchanged value sends nothing.
- T5b: the date is rune-kit's calendar with a typed field, the time list is the schedule's quarter hours drawn inside the picker, since a date-time needs both in one popover. A typed date without a year that has passed means next year (`typed_date`).
- T5b: `picker.rs` is on the own-modal list of `motion_rules.rs`: a popover with no scrim.
- T5b: the older-look fields of `ControlRow` (`label`, `kind`, `style`) stay. The T4b line saying T5 drops them is left to a later task.
- T5b: a picker opened by a dialog (owner `None`) is not closed by the message check; T8 closes it with its dialog.
- Fix wave: `chat.command` is sent once, never again on a 429: an app must not run twice, and a token that waited is too old for its dialog. The command then fails and the draft comes back.
- Fix wave: a legacy link button is live with the switch off, on purpose: it only opens its link and calls nothing at Slack (decision 4).
- Fix wave: `ControlRow` is only `press` and `control`. Replaces the T4b, T5a1 and T5b lines on the older-look fields and the T4b line on an ephemeral's disabled `control`.
- Fix wave: a choice whose call failed may be sent again, though the dialog keeps showing it. Adds to the T7 line on failed actions.
- Fix wave: a chosen person or conversation that is not known shows as "Unknown user" or "Unknown conversation". People are looked up by id, conversations are not.
- Fix wave: a mention in an option label reads "@user", "@group", "#channel" or "@here".
- Fix wave: a menu of its own options without any is disabled.
- Fix wave: the depth of 3 dialogs counts one app's stack, not dialogs of other apps under it.
- Fix wave: a dialog that never loaded counts as `notify_on_close`, so closing it sends `views.close`.
- UI fixes: every popover, picker, menu and confirm the user did not close goes through `drop_app_popups` or its parts, which closes core's menu without sending.
- UI fixes: a busy control stays focusable (`aria_disabled`); in a message the arrows only move between radios; a group of checkboxes or radios is named after the text above it.
- UI fixes: the demo's "People to tell" asks first, to try the confirm of a multi menu.
- Round 2: people an app preselected are looked up with `users.info` with the switch off too, so a disabled menu shows a name. No app is contacted.
