# Reading and layout

Goal: a user can pick a compact message layout, decide where a channel opens and when it counts as read, and set a few
media and emoji choices, all in Preferences and saved on this computer only.

Out: notification settings, emoticon conversion, shortcuts, account sync or any `users.prefs.set`, probing the real
account, slack-live, search results, pins, Later and Activity rows (they draw their own rows, unchanged).

Order: T0, T1, T2, T3, T4, T5, one after the other in this worktree. Each task: tests first, touched tests green, fast gate through
the commit hook, one commit (splits are commits of their own), tick here in that commit. `docs/plans/reading.md` is
deleted in T5.

## Facts

Verified on Slack's help pages (2026-12-24), to go in `docs/reference/preferences.md` with URLs:
- Messages & media pane: "Clean" ("displays member profile photos beside their messages") and "Compact" ("uses less white
  space between messages and hides member profile photos"). No option to show photos in Compact. (help 213893898)
- Emoji: "Show one-click reactions on messages", three emoji the user picks; emoji are larger in messages without text;
  default skin tone is chosen in the emoji picker (hand icon, "Choose a default skin tone"). (help 4406393601683)
- "Automatically play animations in Slack", in Accessibility. (help 228023907)

From memory, marked as guess there: the Mark as read wording below; Compact shows time, then name, then the text on one line,
wrapped lines under the name, and a follow-up message shows its time on hover only; at most 23 emoji are drawn large; hover plays a still GIF.

## Defaults for open questions

| # | Question | Default | To change |
|---|---|---|---|
| D1 | Photos in Compact | none, no option | one setting |
| D2 | Text size in Compact | same font size, less white space, as the help page says | tokens in `geometry.rs` |
| D3 | Clean or Compact at first start | Clean | `Default` of the setting |
| D4 | Mark as read at first start | start at newest and mark read (today) | `Default` |
| D5 | "Where I left off": when is it read | after the usual delay on opening (1 s, focused), though the newest is not on screen, as the wording says; the New line and bar stay. Messages that arrive later while scrolled up stay unread until the bottom is reached (today) | one condition in core |
| D6 | "Leave unread": what still marks | only explicit acts: Esc, Mark as read (bar, menus), mark all, Unreads view. Never opening, scrolling, focus or reconnect | same |
| D7 | Does it cover threads and Activity | no, the choice says "channel"; they behave as today | - |
| D8 | Confirm before marking everything read | off (today) | `Default` |
| D9 | Large emoji | on (Slack), at most 23, a line with other content is never large | constant in core |
| D10 | Animations | on (today); off: still, plays while the pointer is over the picture | `Default` |
| D11 | One-click set | most used (today); or three of the user's own; or not shown | `Default` |
| D12 | Skin tone | the account's own until one is chosen here; never written to Slack | - |
| D13 | Where the animation switch sits | Messages pane, under pictures; an Accessibility pane comes with its own piece | move one row |

## T0 Prune and split [x]

- `docs/review-later.md` under 700 lines: drop entries that are answered, superseded (by docs/decisions.md or the code) or
  outdated, move the misfiled bullets of "Phase 3 live check" to their section. An open live check is never dropped.
- Split without behaviour change, a commit each: `app/src/ui/messages.rs` (753; row drawing to `ui/message_row.rs`),
  `app/src/ui/intake.rs` (768; read reporting to `ui/read_report.rs`), `core/src/view.rs` (728; rows and grouping out). `sync/command.rs`
  (751) only if a task pushes it near 800.
- Baseline before any change: `scroll_bench` and `memory_bench` (release), three runs each, saved with sha in the scratchpad.

## T1 Compact layout [x]

- `core/settings.rs`: `layout: MessageLayout { Clean, Compact }` (serde lowercase, bad value falls back to Clean).
- App only, read from `s.settings` while drawing (no core rebuild): the shared `row_in` covers channel, thread, Threads and
  Unreads, plus `ephemeral.rs`, placeholders, and the height estimate per layout.
- Compact row: time column (width fits the longest time in the current clock, right side aligned to one text edge), then the content column. Header row: bold name
  (clickable, with APP tag and whatever clean puts beside a name) inline before the text of the first paragraph; wrapped
  lines start at the content edge. When the body does not start with a paragraph (code, list, quote, file only, blocks, edit box open)
  the name stands on its own line. Follow-up row: time on hover only, same column, no layout shift. Reactions, files,
  attachments, thread link, saved, pinned and failed lines, New line and day line align to the content edge.
- `ui/prefs/messages.rs`: radio group "Messages" with "Clean" and "Compact" first in the pane.
- Switching: at once, in every open list; the message at the top of the view stays within 1 pt, a list at the bottom stays at the bottom.
- Tests (`app/tests/compact.rs`, `core` settings): `layout_roundtrips_and_bad_value_is_clean`;
  `compact_row_has_time_then_name_then_text_on_one_line`; `follow_up_has_no_name`; `code_first_message_puts_name_on_its_own_line`;
  `switching_layout_keeps_the_top_message` (channel scrolled up, thread open); `switching_at_the_bottom_stays_at_the_bottom`;
  `edit_box_opens_and_saves_in_compact`.
- Scenes: compact channel with thread open, compact narrow window (`MIN_WINDOW`), Messages pane; light and dark.

## T2 Mark as read [ ]  Model: opus

- `core/settings.rs`: `on_view: OnView { LeftOff, Newest (default), NewestUnread }`, `confirm_mark_all: bool` (false). Core gets it as
  `SetDisplay` does, for every workspace, before the first open; a workspace added later gets it too.
- Pane "Mark as read" (`ui/prefs/mark_read.rs`): "When I view a channel:" with "Start me where I left off, and mark the channel read",
  "Start me at the newest message, and mark the channel read", "Start me at the newest message, but leave unseen messages unread";
  a switch "Prompt to confirm when marking everything as read".
- The rule lives in core, in one function that every automatic mark passes: `NewestUnread` refuses it. The app only reports what
  is on screen. In `NewestUnread` a new message in the open conversation raises its unread state (`at_latest` must not swallow it), and
  sidebar, Dock and tray counts agree.
- `LeftOff`: a conversation with unread opens with the first unread message near the top, New line in view (the same place as the bar's
  jump, instant), loading the window around it when it is not cached; with nothing unread at the newest. A failed load falls back to the newest. A jump
  (link, search, notification to a message) wins over it. Marking per D5, to the newest known message at opening, never beyond it.
- Changing the setting: a pending automatic mark is cancelled when the new choice refuses it; a queued explicit mark is always kept.
- Manual "mark unread" holds win over every automatic mark, as today.
- Confirm: Shift+Esc and the Unreads button ask in the app's dialog when on; Enter confirms, Esc cancels and marks nothing; Undo stays.
- Tests (`core/tests/read_state/on_view.rs`, `app/tests/on_view.rs`): per choice, what is sent on open, scroll to bottom, focus,
  reconnect, new message, switching away before the delay; explicit marks still sent in `NewestUnread`; change of choice during the delay;
  held conversation; mark target never beyond the newest at opening; `LeftOff` place with cached and uncached first unread, failed load, jump; confirm on and cancel sends nothing.
- Scenes: the pane, the confirm dialog.

## T3 Emoji choices [ ]

- Settings: `large_emoji: bool` (true); `one_click: OneClick { MostUsed (default), Own([name;3]), Off }`; `skin_tone: Option<u8>` (None
  is the account's; 1 is no tone, 2 to 6 the tones).
- Core decides per row: `only_emoji` when the message is 1 to 23 emoji and white space, no other block, attachment or file text. App draws
  them at the large size (a guess, 32 px at Slack's 100 %) in both layouts and in threads; unknown emoji names stay text and are not large.
- One-click: the toolbar shows the set; "Own" shows three buttons in the pane, each opening the emoji picker; a removed custom emoji falls back to a
  most used one. The chosen three carry the skin tone.
- Skin tone: applied by `:` autocomplete (already), picker and one-click reactions through one core helper, only to emoji
  that have tones; chosen in the pane and applied at once. An emoji already toned is not toned twice.
- Tests in core: `only_emoji_*` table; own set, fallback, off; tone helper table; precedence of local over account tone. App: one test that a choice in the pane changes the toolbar.
- Scenes: emoji-only message (one, several, mixed text) light and dark.

## T4 Animations [ ]

- Setting `play_animations: bool` (true), switch "Automatically play animations". Off: pictures and custom emoji in messages stand on
  their first frame; a GIF in a message plays while the pointer is over it and goes back to still when it leaves. The large view plays always (the user opened it). The GIF picker plays on hover.
- Uses Rune's `AnimationControl` or first-frame limit. A still list must not decode or keep all frames. Preflight first: if custom emoji
  cannot be stopped cheaply (over about 150 lines or a Rune change), drop that part and list it.
- Test: a still GIF asks for no frames, hovering does, switching applies at once.

## T5 Close [ ]

- After-bench: same commands, three runs, clean and compact, next to the baseline. A regression in Clean over 5 % outside the noise is looked into.
- `docs/reference/preferences.md`, README features, decisions (layout, on view rule and D5 to D7, local only), D1 to D13 in short in `docs/review-later.md`.
- Snaps from the scenes, light and dark. Plan file deleted. Landing per the contract.

## Rulings from the plan review (they win over the task text)

T1
- Inline name: a bold text run at the start of the first `Inline` (`inline.rs`), linked with `user_link(id)` (`links.rs` anchors the profile
  card to it). Rune's inline box needs a fixed width, so only the APP tag and status emoji are boxes. Shift keyword ranges by its length;
  `Words` includes the name (`right_click.rs` indexes by drawn offset). The name in selected and copied text is fine.
- First block is not a paragraph, or no text: name on its own line. While editing the name is hidden, as Clean does.
- One `content_inset(layout, clock)` replaces the three `GUTTER + AVATAR + AVATAR_GAP` sums; the pins row stays Clean. Two time column widths, by clock.
- Search results stay Clean; their placeholders too.
- Follow-up time: on hover and keyboard focus.
- Reading place on a switch: `keep_on_screen` with an instant commit, holding the first row whose top is visible, as `ease_folds` does; a list at the
  bottom holds nothing. Threads and Unreads need `on_visible_rows`. Never re-key rows. Height estimate per layout: one line.

T2
- Core gets the choice as a start argument beside `Display` (`sync/launch.rs`) and a command `SetChoices` for changes; not inside
  `Display`, which rebuilds rows. Check that a change while signed out is kept.
- One gate `auto_mark_allowed`, checked under the lock that marks: in `ViewedLatest`, after the sleep in `mark_after_delay`, and in `at_latest`.
- `LeftOff` has its own `open_mark {channel, ts, token}` set at the open and a "conversation seen" report (active workspace, focused, nothing over
  it, whatever the scroll). Losing sight stops the timer, return restarts the whole second with the same target. `ScrolledAway` leaves it alone.
  Mark unread, an explicit mark, deselect, a view or another open cancels it, all through one helper.
- `Model::mark` clears unread and mentions: when something newer than the mark is known, those stay. `send_wish` then must not
  report a failure as "Could not mark as unread": the intent travels with the wish.
- A choice change clears the app's `reported` state in every workspace, so the new rule is applied to what is on screen. An automatic mark already queued was allowed then and is sent.
- A notification click is a normal open; only `JumpToMessage` overrides the place.
- `LeftOff` place: first unread cached with a row at or before the cursor: scroll in the same step as the open. Else wait for history, then place,
  then load the window around it if still missing; never both at once. Failed load, unknown `last_read` or only own messages after it: newest.
  Few unread, all visible: keep following the bottom. Reopening the open conversation moves nothing. Place by `divider_cursor`, not `last_read`.
- `NewestUnread`: own posts send no mark; Slack's own cursor events still apply.
- One `ask_mark_all` for Shift+Esc and the Unreads button, modelled on `broadcast_confirm.rs`; the position is taken when confirmed; nothing unread, no dialog.
- Extra tests: message or mention during the second; bottom then `ScrolledAway` keeps the open mark; A, B, A within the second; choice changed there and back; blur,
  covering thread or search; mark unread; another device reads past the target; window load finishing after the mark; rate limited mark then change of choice;
  reconnect at the bottom in `NewestUnread`; hidden workspace; short unread list still follows new messages.

T3
- Own one-click set overrides only what the toolbar shows (`model/view.rs`), not the ranking (`model/ac.rs`). Base names are stored.
- The local tone is its own field; `sync/share.rs` keeps writing the account's. Reacted already in another tone: the button shows as yours and removes that one.
- Core always computes `only_emoji`; the app applies the setting, with its own line height and larger custom emoji images.

T4
- `ImageLimits::with_first_frame_only(true)`, not `AnimationControl` (it keeps every frame). `Media` cache key gets `still`; the other variant is dropped on a switch.
  Prove first that Rune's image cache separates loads by limits.
- Custom emoji: one flag in `reactions::custom_pixels`; they do not play on hover. Pictures show the still until the animation is ready.
- Test through `is_animated()`, and both variants of the same bytes side by side.
