# Motion

Casper's motion rules were written for a mobile app. They are adapted here to a Mac desktop app. Tokens live in `crates/app/src/ui/motion.rs` (`Motion`) and nowhere else; the test `no_literal_durations_outside_motion` enforces it.

## Rules

- Anything that appears, disappears, swaps or changes size animates subtly: a fade or a size change of 150 to 300 ms. Nothing slides inside a page; only content the user drags may slide.
- Content swaps fade through, not cross-fade: the old content fades out over the first half of 250 ms, the new content fades in over the second half, and the size eases over the full 250 ms. `ui/switcher.rs` is the one component for it (`fade_through`, `fade_through_slot`; `instant` for a deliberate instant swap).
- Things that move together share one start and one curve (a button and its label, a banner and the list below it).
- Content that lands while its screen is still appearing comes in with it (instant). A slow load still fades from loading to content.
- The channel browser's list and the pinned list fade from loading to content. Their data arrives in a commit no input caused, so `State::wake_refresh` asks for `Tx::animated` when the list's content id changes, unless that is within `MEDIUM` of the surface opening (`State::list_opened`): then it comes in with it.
- A control keeps its place in the tree, so enabling and disabling it fades (opacity), it is not swapped out.
- Any motion the user did not ask for (auto-scroll, auto-focus, implicit motion) goes to Casper as a question. Never just add it.

### Desktop specifics

- Window resize and live dragging of a split or sidebar: layout never animates, it follows the pointer instantly (no smear).
- Hover: the background fades in over `SHORT` and out over `SHORT`.
- Context menus and popovers match native macOS: they appear at once and fade out over `SHORT`. No invented scale or slide.
- Tooltips (`ui/tooltip.rs`) show after `TOOLTIP_DELAY`, at once when another tooltip hid within `TOOLTIP_SKIP`, and fade out over `SHORT`. A reaction's tooltip (`ui/reaction_tip.rs`) always waits `TOOLTIP_DELAY`.
- Dialogs (`modal::layer`, `switcher::dialog_scrim` and `dialog_panel`): the scrim fades in over `SHORT`, the panel fades in over `SHORT` while it scales up from `DIALOG_SCALE` (a no-bounce spring over `SHORT`). On close both play the same in reverse before the layer leaves the tree. A modal that core shows or hides (details and the member list, /status, the channel browser, a form closing on success) does it in a wake-up commit no input caused, which Rune mounts and unmounts at once: `State::wake_refresh` asks for `Tx::animated` whenever any modal appears or goes (`modal_motion.rs`). A channel switch in the same commit stays instant (`switcher::instant`).
- The composer grows a line over `MEDIUM`, bottom-anchored: the box and the blocks around it (`composer.rs`) all ease their frame on the one `Motion::size` curve, so the bottom edge never moves while the top rises. Mixing that curve with Rune's default spring on a parent made the bottom sink (`composer_growth.rs`).
- The search menu (`search_menu.rs`) grows from the bar: its backdrop fades in over `SHORT` while it scales up from `DIALOG_SCALE`, its origin at the top edge above the bar's centre, and its content only fades, so the field never moves. The hint on the bar fades out over `SHORT`. Height eases over `MEDIUM`. When results change, rows that stay glide over `MEDIUM` (at once when the change reorders them, since they would cross), new rows fade in over `HALF_MEDIUM` after the glide, and rows that go are gone at once: no two rows are ever drawn over each other (`search_menu.rs` test). The selection tint fades between rows over `SHORT`; only a moving pointer chooses a row.
- Opening a channel or DM swaps its content instantly, on purpose: Slack does not fade between channels. Later panels, such as the thread panel, open as a size change over `MEDIUM`, with their content fading through.
- The edit box opening and closing (Up, the toolbar or the More menu, then Save, Cancel or Esc) eases the row: its height on `Motion::row_growth` (`MEDIUM`, no overshoot, `fold_glide`, on the row being edited or just closed), the name line and the body fading through (`switcher::fade_through`). Typing and pasting never ease it: the field asks for an instant commit (`edit_motion.rs`). Only that row and the last saved, unsaved or folded one (below) have the glide, so a resize leaves the others as they were. A list at its bottom stays pinned, so the row grows upward and only a row out of sight is revealed (a reveal of a visible row would release the pin); any other list follows the row as it grows.
- Saving or unsaving a message (toolbar, More menu, Later, another client: all arrive as a view change) eases it in one go: the "Saved for later" line and the pale band fade over `MEDIUM` and the row height follows on `Motion::row_growth` (`MEDIUM`, no overshoot, `fold_glide`). The toolbar bookmark swaps outline and filled by fading over `SHORT`. The list's own wake-up commit asks for `Tx::animated` (`State::wake_refresh`), keeps the row below on screen so rows below do not jump, and remembers the row (`State::saved_glide`) so only it eases its blocks; opening a channel and loading rows stay instant. How a list ends decides how Rune moves it at its pinned end (`messages::list_end`): with the composer's room as an element after the growth stack it takes a new extent at once, which the edit box needs to grow upwards (`edit_motion.rs`); from a saved toggle or a fold until an edit box opens or closes or another conversation opens, that room is padding inside the stack, so no row jumps (`saved_motion.rs`). Anything else that ends a list, such as the ephemerals, is a row of the stack.
- Folding a picture or the uploaded images of a message (the caret in the title line) eases the row's height on `Motion::row_growth` like a saved toggle (the row is `State::saved_glide`, so only it glides): the caret turns over `SHORT`, the title row stays where it is under the pointer, so a second click in the same place folds back (`State::toggle_fold` keeps the row itself on screen with `tx.keep_on_screen`; the rows below move). A list at its bottom is the exception: there the bottom stays, so the row below is kept (with none, the list's end holds). The same in the thread pane (`State::thread_at_bottom` reports its end). Reduce Motion folds at once (`fold_motion.rs`).
- The thread pane sits beside the channel while the channel keeps `CHANNEL_MIN_W` (what its header and composer need, zoomed); when it would not, the thread takes the whole message area (the sidebar stays) and its close button brings the channel back (`State::thread_full`). Opening or closing the thread fades through. A resize or sidebar drag across the threshold swaps the two layouts at once (live resizing never animates: the card's layout report calls `tx.instant()`). The channel stays mounted, hidden, under a covering thread, so its scroll position survives.
- A bookmarks bar that lands (or goes) over messages already drawn takes its room from the top of the list at once: the list scrolls by the bar's height in the same instant commit, so no row moves (`bookmarks_late.rs`). A list at its bottom stays there when the bar goes, without a scroll, and a day jump in that commit places the list itself. A list too short to scroll, or less than the bar's height from its top when the bar goes, still moves. Your own "Add a bookmark" eases it with the closing form.
- The recorder in the message box (`ui/record.rs`): the panel fades over `SHORT` while the box eases its height over `MEDIUM`, in and out. Asking, recording, preview and a refusal fade through (`switcher::fade_through`); the bars, the time and Stop's disabling do not ease the layout (the button dims over `SHORT`), and the red dot does not pulse. A change no input caused (a permission answer, the 5 minute cap, an unplugged microphone) asks for `Tx::animated`; a tick does not.
- Dismissing a message only you see removes its row at once, on purpose (`ui/ephemeral.rs`).
- A video's control bar fades out over `SHORT` while it plays and the pointer and keyboard are elsewhere, and in over `SHORT` for either, or on pause. It stays where the pointer cannot hover, and a hidden bar takes no clicks. In the large view the video and the bar count, not the whole viewer. A large view closed by a channel or workspace switch, or because the message or file went, goes without a flight.
- A loading clip's ring turns once per `SPIN`, only while it loads. Reduce Motion holds it still.
- Scrolling is native momentum only. Never add scroll animations; the auto-scroll question rule above still applies.
- Live feel is judged on the Mac, not on a phone.

## Tokens

| Duration | Value | Use |
|---|---|---|
| `INSTANT` | 1 µs | no animation, still on the animation path |
| `SHORT` | 150 ms | hover, icons, enabling and disabling, fade-out of menus and tooltips |
| `MEDIUM` | 250 ms | content swaps and size changes (panels) |
| `HALF_MEDIUM` | 125 ms | one leg of a swap (out or in) |
| `SPIN` | 900 ms | one turn of the loading ring (a loop, `Motion::spin()`) |

`VIEWER` (300 ms) with `VIEWER_CURVE` is the image viewer: the image flies between its place in the chat and its fitted place in the panel (a matched element, `Motion::viewer_flight()`) while the backdrop fades. With the chat image scrolled away, closing is the fade alone. A video opens the same way, its poster flying (the row keeps a still poster meanwhile); it does not zoom or pan. A picture partly out of sight flies from and back to the part that was visible: Rune blends the list's clip over the flight, so the rest comes in with it. For that the list's clip ends at the composer box's top edge, not at the list's bottom under the box (`composer::under_box`); anything the composer covered at rest must stay inside that clip. The day chip is not part of it: a flying picture draws over the chip. Zoom by button or click eases over `MEDIUM`; scroll, pinch and drag follow the pointer at once. The header and control groups fade over `SHORT` when the pointer enters or leaves the viewer.

`CLIP_TICK` (100 ms) is how often a playing clip's position is redrawn: not motion either. `RECORD_TICK` (100 ms) is how often a recording's level and time are read: not motion either.

`TOOLTIP_DELAY` (400 ms) and `TOOLTIP_SKIP` (300 ms) are holds, not motion. `DIALOG_SCALE` (0.96) is the start scale of a dialog panel, not a duration.

Holds are not motion and are not durations of movement, but they time one: `HIGHLIGHT_HOLD` (2 s) is how long the tint of a message jumped to from a search stays whole before it fades out over `MEDIUM` (a delayed opacity animation, so Rune plays it and tells `on_anim_complete` when it ends). `ENTRANCE` (375 ms) is how long a pane opening and the swap of its content take to land; the hold starts after it. Like `SNAP_SETTLE` they live in `motion.rs` and are named so the rules test finds no literal elsewhere. The jump scrolls the row to the middle at once (an instant scroll, not an animation).

| Curve | Easing | Use |
|---|---|---|
| `CURVE` | cubic (0.2, 0, 0, 1), emphasized | swaps and sizes |
| `FADE` | ease-in-out | opacity |

`CURVE` is a single cubic Bezier, the closest Rune has to ease-in-out-cubic-emphasized (two segments). The mobile tokens `MOVE`, `MOVE_CURVE` (hero movement) and `FOLLOW` (keyboard inset) are removed: nothing on desktop moves or follows that way.

## Reduce motion

Follows the macOS "Reduce motion" setting, read from Rune (`Cx::system_reduced_motion`) at the top of the root view. Fades keep their duration; size changes jump to their end. Every duration goes through `Motion::fade_of` or `Motion::move_of`.

## Rune notes

- Rune plays a presence transition only for a commit an input in the window caused. Data that arrives unprompted lands at once, so the wake-up that publishes a status change and the sign-in result call `Tx::animated`. A status change that lands within `MEDIUM` of the window's start (`Tx::clock`) does not, so it comes in with the window.
- The swap uses `transition_opacity_motion` (exit over 0 to 125 ms, enter delayed by `enter_delay(125 ms)`) and `frame_motion` for the size. An exiting element leaves layout at once, so the container takes its new size straight away and eases its drawn frame. Whatever sits beside it (the message body under a banner, a column around a note) gets the same `frame_motion(Motion::size(Motion::MEDIUM))`, so both move from the same start on the same curve.
