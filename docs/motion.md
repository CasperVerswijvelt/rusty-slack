# Motion

Casper's motion rules, adapted to a Mac desktop app (no sheets, no keyboard inset). Tokens live in `crates/app/src/ui/motion.rs` (`Motion`) and nowhere else; the test `no_literal_durations_outside_motion` enforces it.

## Rules

- Anything that appears, disappears, swaps or changes size animates subtly: a fade or a size change of 150 to 300 ms. Nothing slides inside a page; only content the user drags may slide.
- Content swaps fade through, not cross-fade: the old content fades out over the first half of 250 ms, the new content fades in over the second half, and the size eases over the full 250 ms. `ui/switcher.rs` is the one component for it (`fade_through`, `fade_through_slot`; `instant` for a deliberate instant swap).
- Things that move together share one start and one curve (a button and its label, a banner and the list below it).
- Content that lands while its screen is still appearing comes in with it (instant). A slow load still fades from loading to content.
- No animation where it would smear (live scrubbing).
- A control keeps its place in the tree, so enabling and disabling it fades (opacity), it is not swapped out.
- Opening a channel swaps its content instantly, on purpose: Slack does not fade between channels.
- Any motion the user did not ask for (auto-scroll, auto-focus, implicit motion) goes to Casper as a question. Never just add it.

## Tokens

| Duration | Value | Use |
|---|---|---|
| `INSTANT` | 1 µs | no animation, still on the animation path |
| `SHORT` | 150 ms | icons, menus, enabling and disabling |
| `MEDIUM` | 250 ms | content swaps and size changes |
| `HALF_MEDIUM` | 125 ms | one leg of a swap (out or in) |
| `MOVE` | 400 ms | hero movement |

| Curve | Easing | Use |
|---|---|---|
| `CURVE` | cubic (0.2, 0, 0, 1), emphasized | swaps and sizes |
| `FADE` | ease-in-out | opacity |
| `MOVE_CURVE` | ease-in-out cubic | hero movement |
| `FOLLOW` | ease-out | following the pointer |

`CURVE` is a single cubic Bezier, the closest Rune has to ease-in-out-cubic-emphasized (two segments).

## Reduce motion

Follows the macOS setting, read from Rune (`Cx::system_reduced_motion`) at the top of the root view. Fades keep their duration; movement and size changes jump to their end. Every duration goes through `Motion::fade_of` or `Motion::move_of`.

## Rune notes

- Rune plays a presence transition only for a commit an input in the window caused. Data that arrives unprompted lands at once, so the wake-up that publishes a status change and the sign-in result call `Tx::animated`. A status change that lands within `MEDIUM` of the window's start (`Tx::clock`) does not, so it comes in with the window.
- The swap uses `transition_opacity_motion` (exit over 0 to 125 ms, enter delayed by `enter_delay(125 ms)`) and `frame_motion` for the size. An exiting element leaves layout at once, so the container takes its new size straight away and eases its drawn frame. Whatever sits beside it (the message body under a banner, a column around a note) gets the same `frame_motion(Motion::size(Motion::MEDIUM))`, so both move from the same start on the same curve.
