# Keys and input (piece 11)

User goal: find every shortcut in one place, use Slack's daily ones, and type ":)" to get an emoji.

## Scope
In: shortcut list, one key table, missing shortcuts whose action exists, Enter checks and gaps, emoticons, issue #134, `still_named` in refine and retry.
Already on main (checked 2026-12-24, 3e70b57): the Enter setting (`EnterKey`, prefs/messages.rs) in all five boxes. Most Slack shortcuts.
Out: an Advanced pane (nothing belongs there), a People view, unsend, snippets, canvases, huddles, downloads: no action exists, so no key and no row. Edit boxes have no autocomplete: not this piece.

## Two lanes
A (this worktree, branch keys-and-input): A1 then A2. B (worktree keys-and-input-b, branch keys-and-input-b): B1 then B2. B merges into keys-and-input after A2.

## A1. One table for keys and list (no behaviour change)
- [ ] Core: new `crates/core/src/shortcuts.rs` (a folder if it nears 800 lines), no Rune.
  - `Platform { Mac, Other }`, `Platform::here()`. `Key { Char(char), Digit, Up, Down, Left, Right, Enter, Esc, Tab, Delete, F(u8), PageUp, PageDown, .. }`. `Chord { primary, ctrl, alt, shift, key }`. `Digit` is any of 1 to 9 and shows as "1 to 9".
  - `Scope { Window, Message, MessageBox }`: where the chord is looked up. `Action`: one enum variant per thing a key does.
  - `Binding { action, scope, group, label, mac: &[Chord], other: &[Chord], by: App | Toolkit }`. The first chord is shown, all are accepted. `Toolkit` = Rune does it (bold, italic, underline, undo, redo, F6): listed, never dispatched. Option+click rows are `Toolkit`-like rows with a click in place of a key.
  - `find(platform, scope, chord) -> Option<Action>` and `sections(platform, enter: EnterKey, query: &str) -> Vec<Section { title, rows: Vec<Row { label, keys: Vec<String> }> }>`. Key names: glyphs on macOS, "Ctrl+Shift+K" elsewhere; reuse the app's `tooltip::chord_label` rules by moving them to core, not copying.
  - Send and New line rows follow `EnterKey`: Sends = Enter and Cmd+Enter / Shift+Enter; NewLine = Cmd+Enter / Enter and Shift+Enter.
- [ ] App: one function turns a Rune key event into a `Chord`. keys.rs, read_keys.rs, nav_bar.rs, format_strip.rs, composer.rs and the message keys call `find` and match on `Action` (exhaustive, no wildcard arm that hides a new action). Conditions (modal open, typing, consumed) stay where they are. Tooltips that show a chord take it from the table.
- Lists, menus, pickers and dialogs keep their own arrow, Enter and Esc handling: generic, not in the list.
- Tests, core: no chord twice in one scope per platform; every binding has a label, group and a chord on both platforms (or is marked mac only with a reason); names per platform; Enter rows in both modes; query matches label and key name, no case. App: existing key tests stay green unchanged; a rule test that app source matches primary chords only through the table (short allow list with reasons); each Toolkit chord does its thing in a box.

## A2. The list and the missing keys
- [ ] Keyboard shortcuts panel: a modal like the channel browser (`modal::layer`, `begin_modal`, `restore_focus`, `modal_kinds`), new file `ui/shortcuts.rs`. Title "Keyboard shortcuts", find box focused on open, sections with rows of label and keycaps, "No shortcuts match" when empty. Cmd+/ toggles it from anywhere, also while typing; the "/" may need Shift on some layouts, so both count. Esc closes and gives the focus back. The list scrolls with wheel, Up/Down and Page keys. Not over another modal: then Cmd+/ does nothing. Motion: the shared modal tokens only.
- [ ] Workspace menu item "Keyboard shortcuts" with its key, under Preferences.
- [ ] Cmd+Shift+\ opens the emoji picker for reacting: the focused message, else the newest message that can take a reaction in the pane that has the focus (thread box: the thread). Also accepts the shifted character and Slack's alternates "`" (and on macOS "#", the same key on AZERTY). Nothing when no message can take one or a modal is open. Picker closing gives the focus back to the box it came from.
- [ ] Right opens the thread of a focused message, as T.
- [ ] Ctrl+2 and up open the rail's views in the order shown (Alt off macOS, as Ctrl+1 and Ctrl+0 today). Ctrl+PageUp and Ctrl+PageDown go to the previous and next one, wrapping.
- [ ] Cmd+Shift+S opens and closes the workspace menu.
- [ ] Cmd+. closes whichever right pane is open, if the app has others than the thread.
- Not bound: Cmd+Shift+E (Slack: People, which the app lacks), F1, Cmd+Z unsend.
- UI states: open, found, nothing found, long list scrolled, both themes, minimum window size.
- Tests: Cmd+/ opens, toggles, keeps the draft and restores focus; find filters; the list shows the Enter keys of the chosen mode, live; react targets (focused, newest, thread, none, modal open); Right; rail keys; Cmd+Shift+S. A demo scene for the list, a snap script for light and dark.

## B1. Search leftovers
- [ ] #134: Enter opens a focused filter chip, its clear button and the sort button, as Space does. Prefer the shared clickable path so Enter works on every focused control with no text input behind it; if that changes more than chips, keep it to search.
- [ ] `still_named` in `search_state/refine.rs` (chip change, sort) and `before_retry`: a person renamed mid-search is dropped the same way as on a resubmit. One helper, no copies.
- Tests: Enter on chip, clear and sort; renamed person on chip change, sort and retry, and a not renamed person kept.

## B2. Emoticons, typed code fence, Enter gaps
- [ ] Core `emoticons.rs`: `at_end(text_before_caret) -> Option<(Range<usize>, &'static str name)>`. Whole word only: the start of the line or whitespace before it. Table (Slack's emoji data): `:) :-) (:` slightly_smiling_face, `;) ;-)` wink, `:D :-D` smile, `=) =-)` smiley, `:> :->` laughing, `:( :-( ):` disappointed, `:'(` cry, `>:( >:-(` angry, `:p :-p :P :-P :b :-b` stuck_out_tongue, `;p ;-p ;P ;-P ;b ;-b` stuck_out_tongue_winking_eye, `:o :-o :O :-O` open_mouth, `:| :-|` neutral_face, `:/ :-/ :\ :-\` confused, `:* :-*` kissing_heart, `<3` heart, `</3` broken_heart, `:o)` monkey_face. Left out on purpose: `8)`, `C:`, `c:`, `D:` (they eat "point 8)" and drive letters).
- [ ] The box: typing whitespace (space, Enter for a new line, Shift+Enter) right after an emoticon replaces it with the emoji the autocomplete would insert, as an own undo step after the space, so one undo gives the typed text back and it stays. Only typed input: never paste, undo, redo or a loaded draft. Never in code, a code block, a link or a line that is a slash command.
- [ ] Sending: an emoticon at the very end of the message is converted in what is sent (message, thread, new message, scheduled, by key or button). Saving an edit does the same only when the message did not end with it before.
- [ ] Setting `emoticons: bool`, default on (Slack's), saved on this computer. Switch "Convert typed emoticons to emoji" in the Messages pane straight after the Enter group.
- [ ] Typing ``` at the start of a line makes that line a code block, as Slack does and as "> " does for quotes: own undo step, not inside code. Rest of the line goes into the block.
- [ ] Enter tests that are missing, both modes, all boxes through one table: numbered list, empty item leaves the list, Shift+Enter in list and code, Cmd+Shift+Enter does not send, typed fence then Enter adds a line and does not send.
- `richtext_edit.rs` (786) and `composer.rs` (763) are near the 800 limit: new code goes in a new file.
- Tests, core: each emoticon; not in "10:30", "http://x", "a:)", "foo:/bar", ":)x"; longest wins (`>:(` over `:(`). App: converts on space; undo restores and a further space does not convert it again; off switch; not in code, code block, link, slash command, paste; send converts the tail; an unchanged edit tail stays.

## Rulings from the plan review (they win over the tasks above)
A1
- Today's matching is not exact, keep it: zoom ignores Shift (AZERTY needs it for Cmd+0), `format_strip::shortcut` ignores Ctrl and Logo, Alt+Up/Down reads Shift as "unread only", Alt+digit off macOS allows Shift, off macOS Ctrl arrives as `cmd` and `ctrl` together while scripted tests send one. So `Chord` has an "any Shift" state, the event is normalised per platform, and call sites keep their order. First pin the accepted sets of today in tests, then refactor.
- `Digit(from, to)`; the "no chord twice" test checks ranges for overlap.
A2
- "/" with Shift: German and Nordic layouts send Cmd+Shift+7 for it, the ordered list chord. When the physical key is Digit7 and a message box has the focus, the list chord wins.
- React also matches the physical Backslash key (`tx.physical_key()`): US sends "|", AZERTY has no plain "\\".
- Newest message = the newest visible one in the pane (its anchor must be mounted); no scrolling.
- The emoji picker stores where to give the focus back; today a message target always goes to the pane's composer.
- Rail: Ctrl+2 to 5 are the rail's views in order. PageUp and PageDown skip More; Unreads and Threads count as Home.
- The list is an entry in `modal_kinds` and `MODAL_KINDS`; its own Cmd+/ closes it although `modal_open()` is true.
B2
- The autocomplete must not open for a token that is exactly an emoticon (":-D" matches flags today and Enter would insert one). Test Enter with it.
- One core transform on the document for sending, applied before `ask_broadcast`, in `schedule_target`, and wherever a sent or scheduled document is compared with the box (`pending_files.rs:227`), so the box still clears.
- Enter and Shift+Enter arrive as `InputCause::LineBreak`: accept it for emoticons only.
- Replace inside `undo_group`, only when the character just before the caret is the whitespace just typed. "Never in a link or code" checks the marks and pills over the emoticon's range.
- `>:(` at the start of a line becomes a quote: accepted.
- Fence: on the third backtick when the line holds only two before the caret. Test leaving the block.
- Scheduled edit follows the edit rule (compare the old tail with the new one). The forward note converts as a send.

## Decide yourself
Labels and group names (follow Slack's help page wording: basics, conversations, messages, formatting), exact files. Anything else unsettled: follow Slack, smallest reversible choice, list it in the report.

## Defaults taken
- Emoticons on by default; `8)`, `C:`, `D:` not converted.
- The list is a centred modal, reached by Cmd+/ and the workspace menu.
- Cmd+Shift+\ without a focused message takes the newest one, not the hovered one.
- Typed ``` makes a code block.

## Close
README features, docs/live-testing.md, decisions.md lines, drop this file, close #134.
