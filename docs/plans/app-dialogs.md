# The dialog an app opens (#103)

User goal: fill in and send the form an app opens after a press, without leaving the app.

Branch `app-dialogs`, from main at the landing of the message controls. The core part (state, checks, sending, demo) is on main: `slack-core` `dialogs/`, `sync/dialogs.rs`, `demo/dialogs.rs`. This draws it. The file is deleted at close.

Look: approved by Casper ("Build it"). Pictures: `/private/tmp/claude-504/-Users-casper-Developer-rusty-slack--claude-worktrees-bridge-cse-01Weuj8VFaiz5au6izKWgFhx/89705fd4-b31e-5031-b8d7-7b350a2ce259/scratchpad/dialogs/` (form, errors, submitting, loading, failed; light and dark, 1200x800 at 2x). Mockup code: branch `app-dialogs-mockup` (b14d524), `crates/app/src/ui/app_dialog.rs`. Take the look and the numbers, not the code.

## Scope

In: the screen, everything in it usable, the demo way in, tests of the multi-step path, live check steps L9 to L13, L15, L16.
Out: `file_input`, `rich_text_input` and other unsupported elements (core says so in their place); `APP_ACTIONS_AVAILABLE` stays false; App Home; core's request shapes.

## Rules

- `slack-core` decides all data: rows, texts, errors, what is enabled. The app keeps only the text being edited and the focus.
- Scaffolding: `modal::layer`, `switcher::dialog_scrim`, `dialog_panel`; fields as in `form_modal`; controls, popovers and pickers of `ui/controls/`, with owner `None`. No copies: share what is needed.
- An app's link is opened in one function of `ui/controls/`, used by messages and dialogs (another branch reroutes it soon).
- Files under 800 lines, motion tokens only, `docs/motion.md`. No em or en dashes.

## Defaults

1. Escape, Back and the close button close the top dialog; the x closes the whole stack of that app (same root; another app's dialog below shows again). Escape first closes an open menu, picker or confirm.
2. A click beside the dialog does nothing, so typed text is not lost. Alt: closes, as other modals.
3. No question before closing a filled-in form.
4. Focus goes to the first field when a dialog opens, to the first field with an error after a refused submit (it scrolls into view), and back as every modal does (`begin_modal`) when the last one closes.
5. Return in a one-line field submits, or sends the text to the app when core says so (`enter_sends`). In a long text Return is a new line and Cmd+Return submits, from any field.
6. While submitting: fields and submit dimmed, no spinner. Close and x work.
7. The dialog is as tall as its content, at most the window less the usual modal margin; the body scrolls, header and footer stay.
8. Radios in a dialog that report each choice to the app: arrows only move, Space chooses, as in messages. Other radios: arrows choose.
9. A dialog that arrives over another open modal or menu closes menus and popovers and goes on top; a modal under it stays.
10. A workspace switch hides the dialog; it is there again, with what was typed, on return.
11. On opening with content already there, everything comes in with the panel. A slow load fades from "Loading..." to the form and the panel's height eases. A push, back or update swaps the content the same way (`fade_through`). An error line eases in. No motion of the scrim between dialogs of a stack.

## States

Loading, ready, submitting, failed (above the buttons), field errors, top error, load failed (only Close), stack depth 2 and 3 (Back), long form (scrolls), long labels, long option text, an empty form (a message only, no submit), small window (minimum size).

## Tasks

### D0 Core and demo: what the screen needs
- [x] R9, R10, R11 below, the filled-in form, a long form, a message-only dialog, a form with every control family (reporting and plain radios, optional select and date), a second dialog on top (`previous_id` set), one whose load fails, and the button in `#app-controls` that opens the form. On a sent form the pressed message says what was sent.
Tests: core tests for `reports` and for no submit after a failed load; demo: press, submit, the message changed; a reporting control in a dialog gets an ok.

### D1 The screen
- [x] New `crates/app/src/ui/app_dialog/` (state, frame, fields), `window.rs`, `state.rs`, `intake.rs`, `commands.rs` (modal kinds), `demo/dialogs.rs` (the form comes filled in as in the pictures; a long form; a message-only dialog).
Text fields: the caret survives a view that lands while typing; core's text replaces a field's only where the writer has not moved on.
Tests: typing sends `SetDialogText` and a view that lands meanwhile keeps the text and caret; a refused submit focuses the first error; close gives the focus back; a workspace switch and back keeps the text; a second press of submit sends one.
Acceptance: the ten pictures, compared by script inside the dialog's rectangle (size, position, and pixel difference reported per picture), differences explained; the long form and the minimum window size looked at.

### D2 Everything in it works
- [x] Menus (single, searched, multi), date and time pickers, checkboxes, radios, buttons, link buttons, overflow, confirm, all from a dialog, over its scrim, closed with it. Stack: Back, x. A demo button in `#app-controls` that opens the form (it was left out before), one that opens a second dialog on top, one form that holds every control family. Motion (default 11). Clear (R12).
Tests: one flow test: press the demo button, fill in, pick from a menu, submit, a field error, change, submit, closed, and the message says what was sent; Escape closes a menu before the dialog; a menu open when its dialog goes away closes without sending; default 8.
Acceptance: snaps of every popover over the dialog, light and dark; no clipped popover at the minimum window size.

### D3 Review and close
- [ ] Area reviews (new screen), fixes, then: `docs/live-testing.md` steps for L9 to L13, L15, L16; `docs/decisions.md`; `docs/review-later.md` (defaults 1 to 5, 8, R12); `docs/motion.md`; README (stays under Coming, off until the live check); this file deleted; full gate; land.

## Rulings and log

Preflight (these win over the text above):
- R1 Order in `window.rs`: the dialog after every other modal, then `menu::view`, `popover_view`, `picker_view`, `confirm_view`.
- R2 Text: keep the last text sent, ignore core's value until core echoes it (the mockup's `seen` rule loses "ab", backspace). A text core refused during a submit is sent again when the phase leaves Submitting.
- R3 `open_control_menu`, `owned_by` and `control()` take an optional owner. No second way for a dialog.
- R4 A dialog version of `stands` (id, stamp, enabled) in `drop_stale`. When the dialog's key changes: `drop_app_popups()`.
- R5 `modal::layer` gets a `click_outside` flag; with false Escape still closes.
- R6 Focus: a flag set at submit and at open, used in `wake_refresh` after `refresh()`. A second equal refusal gives the same view, so a comparison of views is not enough.
- R7 Motion: `wake_refresh` compares a content id (dialog key, loading or not, revision of the view) and the set of errors, with the `list_opened` guard. Panel, header and footer share one `frame_motion`.
- R8 Element keys: dialog key plus block and action id, never the row's index.
- R9 `InputRow.reports: bool` in core; `choices::group` takes a flag in place of deciding by owner. Radios outside an input always report.
- R10 No submit button when the load failed (`view_data::view`).
- R11 Demo: `app_used` answers a dialog's container; `dialog_asked` takes the bot of `#app-controls` too; `dialog_submitted` remembers the pressed channel and ts and edits that message.
- R12 An optional field can be emptied (`can_clear`, `Choice::Cleared`): a small x in the box of a menu or picker, a "Clear" text button under radios, only while something is chosen. Not in the mockup, so shown to Casper.
- R13 A single menu with its own options opens the plain menu, as in messages. The searching popover only for searched and multi menus.
- R14 Cmd+Return is a key preview on the dialog's surface, before `on_submit`; it always submits.
- R15 "Sends one" counts `view_submit` calls at the source, not commands.
- R16 The one link function covers `controls/mod.rs` and `controls/menu.rs`. Links in text stay in `ui/inline.rs`.
- R17 A `dialog-` id is waited for in a snap (`commands.rs` `open_channel`, `intake.rs`), as in the mockup. Snaps take `--frames 90`. Minimum window 732x540.
- R18 `intake.rs` and `state.rs` are near 800 lines: logic lives in `app_dialog/`, only calls there.
- D0: demo ids `dialog-long`, `dialog-message`, `dialog-controls` ("Add a guest" opens the second), `dialog-second` (on the form), `dialog-no-load`. "Book a room" is the last message of #app-controls.
- D0: the app passes "reports" to `choices::group` as `InputRow::reports` for a field and true outside one.
- D1: `open_control_menu` and `owned_by` take an optional owner; `control()` still needs one (R3, D2).
- D1: a dialog first met mid submit focuses its body, and the first field once it takes input.
- D1: the form and errors pictures are 18 px (9 pt) taller than the mockup code renders (b14d524, rebuilt: same rectangles as the screen). Other differences from the pictures: the title uses Lato Black, added since; the errors screen focuses the field with the error (default 4).
- D1: never build another checkout into this worktree's `target`: workspace crates share names there and stale ones pass as fresh.
- D2: a control outside a field is drawn and works as in a message, with no owner. What it opens stands as long as `app_dialog::stands` finds its control.
- D2: `DialogView.rev` counts the app's replacements: R7's content id is key, loading, rev. Each dialog of a stack has its own scroll viewport and the content swaps inside it. The list that fades in mounts whole, so only the swap moves.
- D2: the date and time popover scrolls its calendar and times where the window is short, and "Set" stays (messages too).
- Review fixes: inside a dialog every link (also a link button or option) opens in the browser, so the form stays, and a mention is plain (default, `links.rs`, `inline.rs`). An update that answers a submit is a new step when it keeps none of the input blocks: then the body starts at the top. A dialog's picture fold is named by dialog and row: message block records keep no block id.
