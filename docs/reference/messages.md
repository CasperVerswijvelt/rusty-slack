# Message rows and composer, hover and unfocused (official Slack, dark)

Measured by pixel scan from Casper's shots in `docs/reference/messages/`. All are 2x macOS
screenshots, so a shot px is 0.5 logical px (official Slack at 100%, used as they are, no `z()`).
x is horizontal, y vertical. Checked by `scripts/check-message-snap` against demo snaps made by
`scripts/gate full`.

- `messages/8.png`: official Slack, a hovered message with an image (986 x 806 px).
- `messages/9.png`: ours, the same message (before this work).
- `messages/10.webp`: left ours, right official, composer unfocused (2000 x 448 px).

## Hovered message with header and image (8.png)

Shot px divided by 2. The hover fill is y 198 to 669 px, the avatar y 214 to 286 px.

| Item | Value |
|---|---|
| Hover fill top to avatar top | 8 |
| Content bottom to hover fill bottom | 8 (the image bottom is y 653 px, the fill ends at 669 px) |
| Avatar | 36 x 36 (x 50 to 122 px), top at the fill's top + 8 |
| Avatar top to the name's ink top | 2 (name ink y 218 to 244 px, with its descender; the cap top is the ink top) |
| Name baseline to the first body line's baseline | 23 (y 239.5 and 285 px, rounded) |
| Name and first body line beside the avatar | the body baseline (285 px) meets the avatar's bottom (286 px) |
| Time stamp | ink y 222 to 239 px, baseline with the name |
| Body, filename line, image | body ink y 263 to 290 px, filename line y 317 to 340 px, image y 357 to 653 px (148 tall) and x 138 to 674 px (268 wide) |
| Avatar to text | 8 (avatar right edge x 122 px, text x 137 px, rounded) |

Ours before: the name's ink top sat about 7 below the avatar top (name line 25 tall), the fill's
bottom was flush with the content (bottom pad 0, top pad 8.1).

## Last message to the composer (8.png)

| Item | Value |
|---|---|
| Last hover fill bottom to composer box top | 16 (fill ends y 669 px, the box border starts y 701 px) |

Ours before: 21 under the row (`LIST_BOTTOM_PAD`) plus the row's bottom pad of 0, so 21.

## Composer unfocused (10.webp, right half official, left half ours)

Peak ink colours, box fill (33, 37, 40):

| Part | Official unfocused | Ours before |
|---|---|---|
| Format strip icons (B, I, U, link, code, dots) | (83, 87, 90) | (190, 194, 197) |
| Bottom row (+, Aa, emoji, @, video, mic, slash) | (190, 194, 197) | same |
| Send arrow, chevron | (102, 106, 109) | (95, 99, 102) |

Casper's note asked for the toolbar, the bottom row and the send button to be muted. The shot
shows only the strip muted: the bottom row is full strength in official Slack and the send button
is dim in both (it is disabled with an empty box). So only the strip is built muted.

| Item | Value |
|---|---|
| Strip icons, unfocused, share of the focused strength | 0.32 ((83 - 33) / (190 - 33)) |
| Change | a fade from muted to full when the composer gets the focus, over `Motion::SHORT` |

## Plus button gaps

Casper's choice, not a measurement of official Slack. Measured on a focused demo snap from the
filled square of the "+" button to the inside of the box border (`scripts/check-message-snap`
asserts left equals bottom within 0.5).

| Item | Value |
|---|---|
| "+" tile to the box's inner left edge | 5.5 (was 13) |
| "+" tile to the box's inner bottom edge | 5.5 (unchanged) |

The rest of the bottom row moves left with the tile. The text field, the strip and the send
block stay.

## Typing line

No shot shows it. Not measured: the text is 12 px (as in `chrome.md`) and the line has its own
row under the box, always there, so the box does not move when someone starts or stops typing.
The gap below the box is the side gap (15.6 in the build, 12.5 x 1.25 zoom) plus the typing row
(15, one 12 px line at line height 1.25), 30.6 in all.

Casper's choice, not official Slack: the line is regular weight, names included, and its cap top
to baseline (9 tall) is centred in those 30.6, 10.6 to 11 above and below, measured on a snap at
100% and 150% zoom, in the channel and the thread pane.
