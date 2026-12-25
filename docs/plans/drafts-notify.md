# drafts-notify

Order: T1, T2 (Drafts & sent), then merge main with `test-binaries` and `vip-emoji`, T3, T4 (notifications), T5 (docs, snaps). One worktree, one branch, a commit per task. No task is `Model: opus`.

## Scope

In: a "Drafts & sent" pane view, local notification choices, small fixes in code touched.
Out: `drafts.*` sync, writing Slack's own preferences, turning scheduling on (`SCHEDULING_AVAILABLE` is a constant, off in the demo too, and stays as it is), edit drafts (kept in memory, belong to a message), failed sends (they stay as rows in their conversation).

## UI task check

Goal: "find what I was still writing and what I sent, without going through conversations" and "decide what notifies me, what it shows and how it sounds".

- Sidebar entry "Drafts & sent" after Later, always there, number of drafts beside it (`TopItem.plain`). It replaces the separate Scheduled row (which only shows with scheduling on).
- The view is a pane like Threads (it covers the conversation), title "Drafts & sent", tabs Drafts, Scheduled (only with `SCHEDULING_AVAILABLE`), Sent. Tabs use `tabs::tab` as People does. Swaps go through `ui/switcher.rs` as the other views' do.
- States. Drafts: empty ("No drafts" with a line on what lands here), rows. No loading state, it is local. Sent: loading placeholders, empty, error with retry, rows, loading more at the end, error on a later page with retry (keeps the rows).
- Keys as in Scheduled and Later: Up and Down move, Enter opens, and the row actions are reachable by keyboard the same way.

## T1 Core: drafts and sent (slack-core, slack-store) (done)

Files: `store/src/lib.rs`, `core/src/drafts.rs`, `core/src/model/mod.rs`, `sync/launch.rs`, new `core/src/drafts_view.rs` (types and builders), new `core/src/sync/sent.rs`, `views/{data,state,build}.rs`, `sync/views.rs`, `sync/command.rs` (one nested variant only, as `ScheduledCommand` does), `nav.rs`, `lib.rs`. Tests in `core/tests/`.

Interfaces:
- `ViewKind::Drafts(DraftsTab)`, `enum DraftsTab { Drafts, Sent }`. `ViewKind::Scheduled` stays the third tab. All three light the same sidebar row and count as one view for history the way Later's tabs do.
- `ViewBody::Drafts(Vec<DraftRow>)`, `ViewBody::Sent(SentList { rows: Vec<SearchRow>, more: bool, loading_more: bool, more_error: Option<String> })`.
- `DraftRow { key, channel: Option<String>, thread_ts: Option<String>, title, kind, avatar, recording: Option<{id, seconds, busy}>, text (preview, one line of plain words, mentions and emoji as names), time (label), can_send: bool }`. Newest first by `updated_at`, ties by key. The model keeps the time beside the text: loaded at launch (the store read returns it, the table does not change) and set in `set_draft`, as the store write lands 400 ms late. Every change bumps a drafts generation, and Drafts joins the `minute` rule of `BuildKey` so time labels refresh. A stray `new-message` key is skipped: the New message pane never saves a draft.
- Title: "#general", the person, "Thread in #general". A draft whose conversation is not known: "Unknown conversation", no open and no send, delete works.
- A slash command draft and one in an archived or otherwise unwritable conversation: `can_send` false for the second. The first can be sent as the composer would.
- `DraftsCommand { Recordings(Vec<UnsentRecording{key, id, seconds, busy}>), LoadMoreSent, RetrySent }`. There is no delete command: `SaveDraft` with blank text already clears model, store, debounce and the quit mirror.
- Recordings: the app holds them for every workspace (`record::Records`). Core gets `Records::unsent_of(team) -> Vec<UnsentRecording>` (tested), the app sends it to that workspace's core when it changes, and core merges it into rows (recording only: the time is `recorded_at(id)`) and count.
- Sent: `search_sorted("from:me" resolved as the search does, page, Newest)`, page 1 each time the tab opens (the old rows stay until it answers), next page on `LoadMoreSent`, one request at a time, a late answer of an older load is dropped, rows deduplicated by (channel, ts). Messages sent in this run that the search does not list yet are put in front (hook: `Model::posted`; and own messages arriving live if that is one line). A message deleted live leaves.
- `top_items`: the new entry; `BuildKey` gets what drafts need (a generation for drafts), nothing is rebuilt while the view is not shown.
- Demo: two or three seeded drafts (channel, DM, thread) if not there already, and Sent through the demo search.

Tests (core): order by time and after an edit; titles for channel, DM, thread, unknown; a blank save during the debounce removes the row and stays gone after a restart; a recording merges with a text draft of the same key and gives a row on its own; count in `top_items` follows; Sent pages, dedupe, stops at the end, error on page 2 keeps rows and retry works, late answer dropped; a message sent now is in front once and not twice after the search lists it.

## T2 App: the view (done)

Files: new `app/src/ui/views/drafts.rs` (and `views/sent.rs` if it gets long), `views/mod.rs`, `sidebar.rs`, `modal.rs` (confirm), `commands.rs` (small), `state.rs` (788 lines: at most a field).

- Draft row: destination with its glyph or avatar, preview (two lines at most), time, hover and focus actions Edit (same as a click), Send, Delete, drawn as the Scheduled rows' actions.
- Open: a conversation as the sidebar opens it, a thread through `Command::OpenThreadFromView{channel, ts}` (closes the view, loads the thread). The conversation or thread arrives in a later publish, so the app keeps one pending intent `DraftIntent { key, send: bool }` that focuses the composer once `pane_info` shows that key, and is dropped by any other navigation, by a failed load and by switching workspace.
- Send: opens the conversation or thread as Edit does and then calls the unchanged `submit(pane)` once, when the pane shows that key. So every question (`@channel`, absent people), pending files and a finished recording work as from the composer. If the draft mentions people, it waits until the member list that question needs has arrived or failed. Where the composer would not send, the text simply stays there. The action is disabled when `can_send` is false or a recording is busy. Reason: the questions and their audiences exist only for a pane on screen (`model/view.rs:264`), so sending from the list itself would skip them.
- Delete: the shared confirm, "Delete draft?" / "This cannot be undone.", danger. It empties the composer the app holds for that key and calls `draft_edited(key)`. A recording goes through `record_step(.., RecordEvent::Discard)`; Delete is disabled while it is finishing or sending. The confirm gets its own bit in `modal_kinds`, before `details_confirm`.
- A row with a recording shows "Voice message, 0:12" (after the text, if any) and the dialog says the recording goes too.
- Leaving rows fold away through the shared helpers (`folds.rs`, `row_hold.rs`), as in Later.
- Sent rows: the search result row if it can be shared as is, else `compact_row`. Click or Enter: `jump_to_message`. More loads near the end as `threads_page_if_needed` does.

Tests (app): open from a row focuses the composer with the text (channel and thread); delete asks, and the composer is empty afterwards; send from the list opens the conversation, sends the doc once and clears the composer; navigating away first sends nothing; a broadcast question still appears; a Sent row opens at its message; scrolling loads page 2.

## T3 Core: notification choices

Files: `core/src/settings.rs`, `on_view.rs` (`Choices`), `notify.rs`, `realtime_messages.rs`, new `core/src/notify_sound.rs`.

- `Settings.notifications: NotifyChoices { thread_replies: bool (true), show_text: bool (true), sounds: { direct, mention, other: Sound } }`, `enum Sound { System (default), None, Ping, Chime, Knock, Pop }`. Loaded field by field, an unknown value is the default. Reaches core through `Choices`.
- `thread_replies` off acts exactly as Slack's `threads_everything` off: following is no reason, being named still is, direct messages keep theirs. Both must be on for a follow to notify.
- `show_text` off: body "New message from Ada", in a thread "New reply from Ada", in a one to one DM, where the title is the person, "New message" or "New reply". The workspace prefix stays. The title stays. Nothing of the text reaches the notifier.
- `Notification.kind: Direct | Mention | Other`. One to one and group DMs are Direct whatever they say; a channel message that names you, your group, a broadcast or a keyword is Mention; the rest is Other (a followed thread, everything, VIP if it notifies by itself). `Notification.sound` becomes `Sound`; "Mute all sounds from Slack" turns every one into `None`.
- On screen: today nothing notifies while the window has focus and that conversation is open; every other conversation does, as Slack. Kept. One gap closed: a reply whose thread is open in the pane while another conversation or a view is shown does not notify (`NotifyCtx.open_thread`, from `Model.thread`; channel and root must match).
- `notify_sound.rs`: the four sounds as mono samples computed in code (short decaying tones, under 0.6 s, no clicks, peak below 0.5). Our own work under the repo's MIT licence, no files, no system sounds copied.

Tests: the thread rule table (local on or off, Slack's on or off, named or not, DM); hidden text for channel, thread, DM, group DM, with a workspace prefix, and that the text is nowhere in the `Notification`; kind table; mute wins; the open thread; settings round trip and bad values; samples start and end near zero, stay in bounds, differ.

## T4 App: Preferences > Notifications and playing

Files: `app/src/ui/prefs/notifications.rs` (375 lines; put the new part in a new file `prefs/notify_here.rs`), `app/src/notify.rs`, new `app/src/sound.rs`, `intake.rs` (794 lines: change lines, do not add).

- Saved through `State::set_choices`, which reaches every workspace. "Mute all" and Slack's thread setting are per workspace, so the disabled state follows the workspace shown.
- A section "On this computer" in the pane: switches "Notify me about replies in threads I follow" and "Show the message text in notifications" (off: "Only who wrote and where"), and three menus "Direct messages", "Mentions and keywords", "Everything else" with System default, None, Ping, Chime, Knock, Pop.
- The thread switch is disabled with "Turned off in your Slack preferences" while `followed_threads` is off. The sound menus are disabled with "All sounds are muted" while "Mute all sounds" is on.
- System default: the notification itself asks the system for its sound, as today. None: no sound. Ours: the notification is silent and the app plays the samples through Rune's `AudioClip`, which works on macOS, Windows and Linux alike. Without an audio device it stays quiet, never an error or a panic. It plays once per batch of notifications taken together, never overlapping.
- Picking one of ours plays it once. System default and None play nothing (the system offers no way to play its own without posting).
- A line under the menus: "Sounds other than the system default also play while your computer is on Do not disturb."
- A `SoundPlayer` trait with a real, a silent and a recording one, chosen as the notifier is: never real under a test, headless, demo or `CLAUDECODE`.

Tests (app): picking plays once and saves; System default and None play nothing; a notification with one of ours posts silent and plays it, with System asks for the system's; a burst plays once; the disabled states.

## T5 Close

README features, `docs/review-later.md` (append, few lines), `docs/live-testing.md` (append: real search order and lag of Sent, sounds on each system), `docs/platforms.md` if it lists notifications, light and dark snaps, delete this file.

## Defaults taken

- D1 Pane, not side list, since the official client covers the conversation.
- D2 Send from the list opens the conversation and sends from its composer, so the usual questions come.
- D3 The view opens on the tab shown last in this run, Drafts first.
- D4 Sounds are made in code, four of them.
- D5 A notification for the open conversation's own thread reply stays quiet while that conversation is on screen, thread open or not.

Decide yourself: spacing, glyphs from the existing icon set, wording of empty lines, test file names. Something unsettled: the cheapest to change, and say so in the report.
