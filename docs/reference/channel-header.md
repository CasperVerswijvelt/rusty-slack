# Channel header (official Slack, dark)

Measured from the right half of Casper's side-by-side shot (`7.png`, official Slack at 100%,
`#app-discussion`). That shot is 1:1 with logical pixels (2559 px wide for a 2560 px wide
screen), so these numbers are logical px at 100% and are used as they are, with no `z()`.
x is from the pane's left edge (the pane spans x 1657 to 2554 in the shot, 898 wide), y from the
pane's top edge (y 47 in the shot). Scripted: pixel scans of rows and columns of the shot.

## Rows

| Part | Value |
|---|---|
| Header, top edge to the divider's top | 95 (y 0 to 95), divider 1 (y 95 to 96) |
| Title row | y 0 to 54, content centred at y 27 |
| Tabs row | y 54 to 95, content centred at y 74.5 |
| Active tab underline | 2 tall, y 94 to 96 (it covers the divider), colour (227, 206, 235) in dark |

## Title row, left

| Part | Value |
|---|---|
| Star button | x 20 to 51 (31 wide), y 12 to 43 (31 tall), radius about 6 |
| Star glyph | 16 px, filled yellow (230, 190, 48) when starred; the button has a dark yellow tint (47, 30, 0) |
| Gap star to name | 12 |
| Name | "# app-discussion" 152 wide (x 62 to 214), bold, about 18 px, text colour `text_strong` |
| Gap name to topic | 24 |
| Topic | x 237, "Display, don't deduce. Also cats." 199 wide, about 14 px, muted (`text_secondary`), one line, truncated |

## Title row, right

All glyphs 20 px wide, the buttons are 32 wide on a 38 pitch (6 gap). Right padding from the last
button to the pane edge: 13.

| Part (left to right) | x ink (from pane left) | Notes |
|---|---|---|
| Member stack | 570 to 627 (58 wide) | 3 avatars, 22 x 22, radius about 5, pitch 18 (4 overlap), y 16 to 38 |
| Member count | 637 to 652 | "12", about 14 px, muted; gap stack to count 10 |
| Apps (grid icon, count) | 674 to 706 | not built |
| Huddle (headphones) + chevron | 724 to 743 and 755 to 764 | |
| Bell | 783 to 802 | centre x 792.5 |
| Search | 821 to 840 | centre x 830.5 |
| Kebab (vertical dots) | 866 to 869 | centre x 868 |

## Narrow pane

Not from the shot. The topic gives way first: it shrinks faster than the name, ends in an ellipsis
before the controls, and at very narrow widths is gone. The name then keeps the less of 112 and its
own width (a short name is never padded).
After that the controls on the right go whole, never cut: the member stack first, then huddle, bell
and search; the menu always stays. A control that does not fit is not built, so it is not in the
Tab order. Reading order is unchanged at every size. The same holds for the tabs row: from the right,
"+" and Pins are left out when they do not fit, and the menu then lists "Pins" and "Add a bookmark"
(the Pins popover hangs from the menu button, inside the pane). Pinned by
`scripts/check-header-snap --narrow` on a 900 wide window and `tests/layout/small_window.rs`.

## Tabs row

Tab boxes sit 4 apart. Each has 10 left and right padding, a 16 px glyph, then the label.

| Tab | Box x | Content x |
|---|---|---|
| Messages (active, white label) | 18 to 120 (102 wide) | 28 to 110 |
| Files and links | 124 to 252 | 134 to 242 |
| Pins | 257 to 323 | 267 to 313 |
| "+" | 328 to 361 | 338 to 351 (14 wide glyph) |

Inactive labels: `text_secondary`. Label size about 14 px, weight 600 to 700.
Bookmarks sit under the tabs row, under the divider (the bar of this app already does).

## What this app builds

| Part | Status |
|---|---|
| Star | works (existing `SetStarred`); disabled without Slack's section list |
| Topic | works, channels only, from `conversations.info` |
| Member stack and count | works, opens the Members tab; faces show once the members loaded, else a people glyph |
| Huddle | disabled (no calls) |
| Bell | works |
| Search | works: Cmd+F with `in:#channel ` |
| Kebab | Channel details, Mark as read, Leave channel |
| Messages tab | active unless Files and links is |
| Files and links tab | the conversation's files and links in place of its messages and box; also in the kebab of a pane too narrow for the tab |
| Pins tab | opens the pinned list popover |
| "+" tab | menu with "Add a bookmark" |
