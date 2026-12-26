# Window chrome, composer and typography (official client)

Numbers `scripts/check-snap` checks a demo snap against, with `slack-ui.md`. Lengths are px at 100% zoom (1 px = 1 pt, the build zoom); x is horizontal, y vertical, from the window's top left. The snap is rendered at scale 2 and read by pixel scan, tolerance 1 px.

Sources: the official-client shots `reference-shots/` (kept out of git; this session could not reread them, so the figures marked "7.png" are from the earlier session's measurement) and the values built in `crates/app/src/ui/theme.rs`.

## Card, borders, rules

| Item | Value |
|---|---|
| Card border | 1 wide, `divider` colour, all round the sidebar plus message area |
| Card corner radius | 12 (outer corners only) |
| Frame left showing right of and below the card | 4 |
| Rule between panes (sidebar, message pane, thread) | 1 wide |
| Rule under the channel header | 1 tall |

## Icon buttons

| Item | Value |
|---|---|
| Hover box | glyph + 2 x 7 padding, square |
| Composer bottom row button | 18 glyph, 32 box |
| Tooltip | on every icon-only button: label, shortcut as keycaps, 400 ms delay, fades out over 150 ms |

## Composer over the list

| Item | Value |
|---|---|
| Official 7.png | composer side gap 22, bottom gap 27 including the typing line, avatar x = composer x (zoom of the shot not recorded, so only the relations below are checked) |
| Side gap, left and right (checked) | 15.6 (12.5 x 1.25 zoom), equal to the avatar x offset from the pane edge |
| Bottom gap (checked) | 30.6: the side gap 15.6 plus the typing row 15 (a 12 px line, always there, so the box does not move when a line shows). Measured by `docs/reference/messages.md` |
| Composer focus ring | 1, outside the box edge (the snap's composer is focused, so the check adds it back to the gaps) |
| Typing line | 12, regular weight throughout (Casper's choice), secondary colour |
| List behind the composer | the list runs 40 under the top of the composer block, a 40 clearance element ends the list after the last row of any kind (ephemeral replies included), so the newest row's hover fill rests 16 above the box (`messages.md`). The list is drawn down to the block's top edge only, that of the box or of a note above it, also beside the box (`composer::under_box`, `motion.md`). Same in the thread composer |
| Growth | a new line grows the box over 250 ms (`Motion::MEDIUM`) with its bottom edge fixed, only the top rises (`composer_growth.rs`) |

## Message rows (as built)

Same px as `slack-ui.md` (the 80% shots, scaled by the build zoom). The build differs from the measured rows there: it follows the official client at 100% (15 / 25 body) and the rows grew with it.

| Item | Value |
|---|---|
| Message row, with header (built) | 47.0 avatar top to next avatar top for a one-line message (measured 42.5): pads of 6.5 above and below the content, the name line 21 tall and lifted 3.5 |
| Message row, continuation (built) | pitch 26.4 for a one-line message, 20 more per extra wrapped line (measured 24.3 and 18) |

## Message text

| Item | Value |
|---|---|
| Body | 15, line height 25 at 100% (measured in the shots: 13 and 18 at 80%), weight 400, colour `text_body` |
| Family | Lato (Regular, Bold, Black, Italic, Bold Italic, embedded; OFL in `crates/app/assets/fonts`), as the official client. Glyphs Lato lacks fall back to Inter and the system fonts. Before it the face was Rune's bundled Inter. Preferences can choose the system font instead |
| Channel header tab label | 14.5, weight 600 to 700. The doc `channel-header.md` says about 14 (read with Inter); with Lato 14.5 puts the tab boxes within 3 of its x values |
