# Slack desktop UI reference

Numbers T6 builds from and a script checks against. Measured from three Retina screenshots of the official Slack desktop client on macOS (kept out of git, `reference-shots/`), plus public sources.

Conventions:

- Every length is px at 1x (1 px = 1 pt). Shots are 2x, so a measured value is the pixel count divided by 2.
- x is horizontal from the window's left edge, y is vertical from the window's top edge. "Pane x" is x minus 275.
- "Casper's theme" marks values that come from the shots' own purple and green theme. The shots are not Slack's default look. The default Aubergine table below is what T6 ships.
- Values are measured by pixel scanning (scripts live outside the repo). Tolerance is about 0.5 px. "approx" means an icon or glyph extent read from antialiased edges.
- Zoom: the client in the shots runs at about 80% zoom. The 22.5 row, the 56 rail and the 12 pt sidebar font are 0.8 x Slack's 28, 70 and 15 px at 100%. T6 builds the numbers as measured here. Divide by 0.8 to get Slack's 100% value.

## Window and columns

| Item | Value | Notes |
|---|---|---|
| Window | 735 x 860 at scale 2 (1470 x 1720 px) | Corner radius about 24 (derived from the 42 px empty run on the top row) |
| Title bar | y 0 to 32 | Hairline (0.5) divider at y 32. Shares the rail colour, spans all columns |
| Workspace rail | x 0 to 56, full height | 56 wide, hairline right edge at x 56 |
| Sidebar card | x 56.5 to 274.5 (218 wide), y 32.5 to 856.5 | Resizable by dragging its edge (sourced below). Top-left corner rounded |
| Divider sidebar to pane | 0.5 at x 274.5 | |
| Message pane card | x 275 to 731.5 (456.5 wide), y 32.5 to 856.5 | 0.5 hairline border, 3 margin to the window edge right and bottom |
| Frame hairline | 0.5 around the pane card | colour in the colour table |

At the window's default 735 wide the pane is 456.5 wide.

## Title bar (y 0 to 32)

- Traffic lights: 14 diameter, centre y 15, first centre x 17, pitch 23 (macOS 26 style, system drawn).
- Back and forward arrows and history clock: icons at x 155 to 215 (approx). Not built in phase 0.
- Search field: x 228.5 to 524, y 5 to 27 (296 x 22), fully rounded, translucent fill (see colours), icon at x 207 to 214, placeholder size not measured.
- Help icon at x 711 to 724.5 (14 diameter), centre y 15. A small app icon sits right of the search field (not built).

## Workspace rail (x 0 to 56)

| Item | Value |
|---|---|
| Workspace tile | 30 wide x 29 tall at x 13.5 to 43.5, y 38.5 to 66.5, radius about 8, 1 ring outline |
| Item pitch | 54.4 (label to label), items centred on x 28 |
| Item order | Slackbot, Home, DMs, Activity, Files, To-dos, Agents & tools (the shots; the plan names Home, DMs, Activity, Files, More) |
| Icon glyph, selected tile, label | see "Rail glyphs" below (pt at 100% zoom) |
| Count badge (Activity) | 12 wide x 13 tall circle at x 34.5 to 46.5, y 247.5 to 260, top right of the icon, 8 pt bold digit |
| Unread dot (Home) | small dot at the tile's top right (size not measured) |
| Bottom group | "+" add-workspace button centred y 743, mode toggle centred y 785, user avatar 29 x 29 at x 13.5 to 42.5, y 812 to 841, presence dot at its bottom right |

Row y (top of each label cap): 121, 175.5, 230, 284.5, 338.5, 393. The two-line label "Agents & tools" runs 447.5 to 463.

### Rail glyphs (look comparison, one side-by-side shot)

Units: pt at 100% zoom (not the 80% shot units above). Source: one 2000 px shot of our app and Slack side by side. Scale derived from the item pitch (ours 68 pt = 83.5 px, Slack 83.5 px): 1.229 px per pt. Pixel boxes are at a 50% threshold, so each length is good to about 0.5 pt. "Before" is measured on a demo snap of main (2 px per pt). Slack's selected item is a filled glyph; ours before only filled the tile.

| Item | Ours before | Ours new | Slack |
|---|---|---|---|
| Glyph box (bounding box, drawn size) | 13.0 to 15.0 | 16.0 to 18.0 (Later 14 wide, an ellipsis 16) | 16.3 to 17.9, mean 17.1 (house 16.9 x 17.3) |
| Stroke | 1.35 | 1.33 | 1.25 to 1.35 (coverage compared with our old strokes) |
| Selected glyph | outline | filled, faded in over `SHORT` | filled |
| Tile | 37.5 x 36.25 | 35 x 35 | 34.6 x 35.0 (raw 35.4 x 35.8 less the edge blur) |
| Tile radius | 10 | 8 | 7.7 (9.5 px) |
| Label cap height | 8.5 | 7.5 | 7.3 |
| Tile bottom to label cap top | 10.5 | 7.0 | 6.5 |
| Item pitch | 68 | 68 | 68 |

Shapes: Home a house with a round door, DMs two overlapping bubbles, Activity a bell, Files stacked sheets, Later a bookmark. Ours are our own paths in `ui/rail_icons.rs`. More is three dots in both states.

## Sidebar (x 56.5 to 274.5)

### Sidebar resize limits

Dragging the divider clamps to a minimum and maximum, and never collapses the sidebar. Hide and show is the separate toggle, Cmd+Shift+D ("Hide sidebar" in `https://slack.com/help/articles/201374536-Slack-keyboard-shortcuts`).

| Limit | Shots' zoom | At 100% | Status |
|---|---|---|---|
| Minimum | 160 | 200 | Derived, not sourced |
| Maximum | 320 | 400 | Derived, not sourced |

Slack publishes no number: its sidebar code is not in the style bundles on `a.slack-edge.com` (checked: `rollup-style-plastic`, `rollup-style-slack-kit-legacy-adapters` and the core JS rollups hold no sidebar width limit) and the help page only says "drag the edge to resize". Derivation: the measured default is 218 (272.5 at 100%); the minimum is about 73% of it, still wide enough for the longest row labels at the 12 pt sidebar font, and the maximum is about 147% of it, a round number that leaves the pane usable in the 1200 wide default window. `theme.rs` scales both by `ZOOM_SCALE` like the rest. Measure on a signed-in client to replace these.

Inner margin: rows and the search field run x 63 to 268 (205 wide), so 6.5 left and right inside the card.

| Item | Value |
|---|---|
| Workspace header row | centre y 51.5. Name x 70, bold, cap height 10 (about 14 pt), chevron x 124.5 to 130.5. Settings icon x 222 to 236 (14), compose icon x 250.5 to 263 (12.5) |
| "Find a conversation" field | x 63 to 268, y 78 to 100 (205 x 22), radius about 6, 0.5 border, icon x 67.5, placeholder size not measured (use 12 pt) |
| Row height | 22.5 (pitch measured over 25 rows: 22.3 to 22.6) |
| Selected row | x 63 to 268, 22.5 tall, radius about 5. Example rect y 359.5 to 382 |
| Row text | 12 pt (cap height 8.5, x-height 6 to 6.5), regular. Unread rows weight 900 (the `#` too; measured by ink against Lato Bold and Black in the Linux client), brighter colour |
| First-level icon (top items, section icons) | glyph x 70.5 to 80.5 (10.5 wide, approx), text starts x 89 |
| Channel row | "#" or lock glyph x 83.5 to 93 (9.5 wide), text starts x 101.5 |
| Direct message row | avatar about 13 x 13 at x 82 to 95 with a small presence dot (about 4) at its bottom right, text x 101.5. Group DM shows a 13 x 13 tile with the member count (you included), 9 bold |
| "Add ..." row | "+" glyph x 85 to 91.5, text x 101.5 |
| Section header | same 22.5 row as an item (icon at x 70.5, text at x 89, regular weight, same colour as items, no chevron), plus 8 extra gap above. Pitch from the previous row 30.5 |
| Divider rule | after the top group: x 66 to 265, y 274.5, 0.5 thick |
| Right-side count | pencil + number (Drafts) right aligned, ends x 260.5. Mention counts are assumed to align the same way (not in the shots) |
| "Unread mentions" pill | floating over the list, x 100 to 222.5, y 827.5 to 849.5 (122.5 x 22), fully rounded, down arrow + bold 12 pt label, 7 above the card bottom. Fill colour table |

Row top = ascender top of its text minus 6.5. Examples (ascender top y): 115 (first row), 137.5, 160, 182.5, 205, 227.5, 249.5.

Order in the shots, top to bottom:

1. Top group: Unread messages, Threads, Huddles, Drafts & sent, Saved, Directories, Agent sessions.
2. Divider rule.
3. External connections (with "Add external people" below).
4. Starred.
5. Channels (with "Add channels" last).
6. Direct messages (people, group DMs, apps).

Which top items show is a user preference (sourced below).

## Message pane (x 275 to 731.5)

### Channel header (y 32.5 to 101.5)

| Item | Value |
|---|---|
| Title row | centre y 52. Channel icon tile 22 x 22 at x 289.5 (radius about 5), title text x 319.5, bold, ascender 10.5, x-height 7.5, about 14 pt, baseline y 56.7 |
| Right cluster | member avatars (3 stacked, about 13 each) + count, apps count, huddle button, bell, search, overflow. Icons 12.5 tall, pitch about 28, last icon ends x 711 |
| Tab row | text centre y 86.7. Tab icon 10.5 at x 295, label x 311, 12 pt assumed, not measured (active one bolder). Active underline y 100 to 102 (1.5 thick), the active tab's width |
| Header bottom divider | 0.5 at y 101.5 |

### Message list

| Item | Value |
|---|---|
| Left gutter | 12.5 (pane x). Avatar x 287.5 to 316.5 |
| Avatar | 29 x 29, corner radius about 6 (squircle feel) |
| Avatar to text gap | 6.5. Text and name start at x 323 |
| Name | weight 900 (F `.c-message__sender`; the slack6 refresh rule says 700, but the Linux client measures 900), cap height 9 (about 12.8 pt), same size as body. Baseline 36 px (18 pt) above the first body line baseline |
| Timestamp | regular, digit height 7 (about 10 pt), 6.5 after the name, secondary colour |
| Body text | cap height 9, x-height 6.5 (about 12.8 pt, so 13 pt), regular, line height 18 |
| Secondary text (file title) | x-height 5.5, ascender 7.5 (about 10.5 pt), secondary colour |
| Header message: avatar top to first body line ascender top | 19.5 |
| Header message with one body line: first body ascender top to next header message avatar top | 23 |
| Continuation line (same author, no header) | row pitch 24.3 for a one-line message, 18 more per extra wrapped line |
| Header message that ends in reactions | body ascender top to reaction pill top 19.5, pill height 19.5, pill bottom to next avatar top 16 |
| Hover | full pane width, colour in the table |
| Reaction pill | 19.5 tall, fully rounded, fill in colour table. Emoji and count sizes not measured |
| Attachment / image | rounded corners, hairline border, left edge at x 323 (radius not measured) |
| Image preview | derived, not measured: box of the image's display size (`display_w x display_h`, in doc units like every length here, at most 288, which is 360 px at 100% zoom: ruling 4), radius 8, 1 px inset border in the divider colour drawn over the image, image fills the box and crops, left edge at the text column. An empty rounded box of the same size shows until it is decoded |
| File card | derived, not measured: 288 wide (360 px at 100%), radius 8, hairline border, 8 above and below. A 36 tile (45 px at 100%) with the `surf-pry` fill (`reaction_fill`) and radius 6, inset 12 from the left, top and bottom (so 60 tall), name bold at body size, `size · type` under it in the secondary size, Download button right: disabled while running, with no downloads folder and once done ("Downloaded"); "Retry" after a failure |
| Sidebar DM avatar | derived, not measured: the 13 x 13 tile of the Direct message row holds the person's avatar, radius 3; the initial on a tinted tile until it is decoded |
| Scrollbar | overlay thumb 6 wide at x 721.5 to 727.5 |

Single-line header message total (avatar top to next avatar top) = 19.5 + 23 = 42.5.

### Day separator

Measured from 2x crops of the official client (3 shots, scale calibrated on the 15 pt message text, about 1.79 px per pt; a 4th shot at about 1.21 px per pt agrees). All in pt.

| Item | Value |
|---|---|
| Label | "Today", "Yesterday", else "Thursday, 17 December" (year only when not the current year), bold 13 pt |
| Pill height | 30.2 to 30.8 (30.5 built), fully rounded, 1 border, fill = pane background |
| Padding | outer edge to text about 16.8 on the left; with the chevron: text to chevron 8.4, chevron about 5, right pad about 12.9. Width with chevron about 181 for "Thursday, 17 December" (text 138.4) |
| Sticky position | 5.3 below the rule under the header chrome, centred in the pane, no divider line while stuck |
| Hand-over | the next day's pill pushes the stuck one up and out, frame by frame with the scroll |
| Before (ours) | 15 pt bold, about 30 tall, 12 + 1 padding, not sticky |

The chip is a button with a chevron (not in the thread pane, where it stays a label). It opens the Jump to menu, left-aligned under it: "Jump to..." heading, Today, Yesterday, Last week, Last month, The very beginning, a divider, "Jump to a specific date" (a month calendar under the chip: opens on the chip's day, no future days, none before the channel was created when that is known). Each entry goes to the first message on or after that day, or the bottom when there is none.

### Composer (channel)

| Item | Value |
|---|---|
| Box | x 291 to 715.5 (425 wide), y 743 to 837 (94 tall), radius about 6, 0.5 border |
| Margins | 16 from the pane's left edge, 16 right, 19.5 above the card bottom. The build differs: 12.5 on all three sides, see `chrome.md`, "Composer over the list" |
| Formatting strip (top row) | 31 tall (y 743.5 to 774.5), icons about 12 wide and 11.5 tall (14.4 px built), pitch 25. Groups 5, 3, 4 with a 1 wide separator after the paragraph icon and after Bullet list (channel-dark.png): bold, italic, underline, strike, paragraph with a small chevron. We leave out the paragraph icon and the divider block (those blocks are not sent in ordinary messages), so ours is built as 4, 3, 3 | link, ordered list, bullet list | quote, code, code block, block |
| Input area | placeholder 12.8 pt at baseline y 789.5, secondary colour |
| Bottom row | centre y 820. "+" button, "Aa" underlined, emoji, mention, separator, video, mic, separator, slash icon in an outlined box, send at the far right (disabled grey) with a chevron |

### Thread (shot: opened full width in the main pane)

| Item | Value |
|---|---|
| Header | back chevron x 296 to 302.5, "Thread" bold at x 320, the channel label in secondary colour after it, overflow icon at the right (x 709 to 711). Header centre y 51.5, same height as the channel header title row. No tab row, no divider under it |
| Root message | avatar 29 x 29 at x 288, top y 87.5. Name weight 900, then the age ("12 minutes ago" style) in secondary colour, then body at line height 18 (first body line top y 109, next 127.5) |
| Composer | x 288 to 718.5 (430.5 wide), y 151.5 to 264.5 (113 tall), 15.5 below the last body line. Strip with formatting icons, placeholder "Reply to thread...", a checkbox row "Also send as direct message" (11 pt secondary), then the bottom icon row and send |
| Replies | none in the shot, so reply row heights are unmeasured. Use the channel message rules (header, continuation) |
| Side panel | the shots do not show the side panel. In the normal layout the thread opens in a resizable panel on the right of the channel (sourced below). Phase 0 builds neither |

## Phase 1 reference numbers

Numbers for the phase 1 screens (thread pane, hover toolbar, reactions, "New" divider, inline edit, delete confirm, emoji picker, send button, connection banner). Convention as above: the "Doc" column is the value T6 builds (px at the shots' 80% zoom, `theme.rs` scales it by `ZOOM_SCALE` to the app's 100% build); "100%" is Slack's own value. A sourced CSS value is Slack's 100% value and Doc = 100% x 0.8. A measured value is Doc and 100% = Doc / 0.8. Statuses: measured (from shot X), sourced (URL), derived (method).

Sources added here, all public and fetched without signing in (find them from `https://app.slack.com/client/`; the hashed names change with releases, so look selectors up by name):

- F = `https://a.slack-edge.com/bv1-13/modern.vendor.8c45d963e27a73a5.min.css` (selectors `c-reaction`, `c-message_actions`, `c-message_kit`, `c-sk-modal`, `c-button`, `c-banner`, `p-emoji_picker`, `c-wysiwyg_container`, `p-flexpane_header`, `p-threads_flexpane`, `c-input_text`) and `https://a.slack-edge.com/bv1-13/application.2ed4fc7ec1a559e9.min.css`.
- G = `https://a.slack-edge.com/bv1-13/modern.vendor.71a5072f4047c1a5.min.js` (the web client's own components: `BaseResizer`, `UnreadDivider`, `ConfirmationModal`, `BroadcastControls`).
- Colour tokens used below (A light / B dark, see the Aubergine section): `surf-pry` #1d1c1d0f / #f8f8f80f, `otl-pry` #7c7a7f / #797c81, `otl-sec` #5e5d6073 / #797c8180, `base-hgl-1` #e3f8ff / #001a2d, `base-inv-hgl-1` #1264a3 / #0a77a7, `content-hgl-1` #1264a3 / #2ba5ce, `base-inv-imp` #e01e5a / #d3305d, `base-ter` #eaeaea / #212428, `base-overlay` #1d1c1db3 / #10121499, `base-inv-hgl-3` #f1b900 / #7e5800.
- Not in the public bundles (lazy client chunks need a session): the channel message list CSS (`c-message_list__unread_divider`, `p-message_pane__unread_banner`), the thread pane width constants and the connection banner component. Those items are derived below and say from what.
- Slack ships a "slack6 visual refresh" variant of some rules (`:where(.use-slack6-visual-refresh)`). Where it differs it is named; the shots (reaction pill 19.5 tall, composer buttons 22) match the non-refresh sizes at 80%.

### Thread reply composer and checkbox row (measured from `thread-dark.png`, DM thread in the main pane)

| Item | Doc | 100% | Status |
|---|---|---|---|
| Composer box | x 288 to 718.5, y 151.5 to 264.5 (430.5 x 113) | 538 x 141 | Measured, thread-dark (already above). Border 0.5, #797c81, fill #212428 |
| Placeholder text | "Reply to thread...", x 298.5 (10.5 inset from the box), cap top y 193.5, baseline y 202.5, cap height 9 (12.8 pt, same as body), colour #9b9b9b | cap 11.25 | Measured, thread-dark. Strings sourced from G: "Reply to thread…" or "Reply…". The side pane's placeholder is "Reply..." (sourced for the pane); the full-width thread view's is "Reply to thread..." (this shot) |
| Formatting strip | no divider under it. Icon glyphs 9.5 to 11.5 wide, 11.5 tall, centre y 167.5 (16 below the box top), first glyph x 298.5, pitch about 25.5 (x 298.5, 324.5, 348.5, 374, 399, 414.5, 444.5, 470, 496, 528.5, 553, 579, 605), colour #b9babd | | Measured, thread-dark |
| Checkbox | 10.5 x 10.5 at x 299.5 to 310, y 219.5 to 230. Corner radius about 2. Unchecked: border #767676 (about 0.5 to 1), fill #3b3b3b | 13 x 13, radius 2.5 | Measured, thread-dark. Checked look not in the shot (derived: fill `base-inv-hgl-1`, white tick) |
| Checkbox label | "Also send as direct message", x 319.5 (9.5 after the checkbox), cap top y 221.5, cap height 7.5 (10.5 pt, Slack caption 13 at 80%), secondary colour (#b9babd; antialiased peak #adaeaf) | 13 px | Measured, thread-dark. Strings for DM, group DM and channel in slack-behaviour.md |
| Bottom row | "+" tile 21.5 x 22.5 at x 294 to 315.5, y 237 to 259.5 (fill #2e3034, radius about 6, glyph colour #b9babd); icons after it at x 347.5, 373, 409.5, 436.5, 470.5; send icon 11 wide at x 672.5 to 683.5, chevron 6 wide at x 699 to 705, both #797c81 (disabled), no tile | tile 28 x 28 | Measured, thread-dark. Tile 28 sourced: F `.c-wysiwyg_container .c-wysiwyg_container__button` is 28 x 28, margin 2, padding 2, radius 4 |
| Row gaps | strip icon bottom y 173.5 to placeholder cap top 193.5: 20. Placeholder baseline 202.5 to checkbox top 219.5: 17. Checkbox bottom 230 to bottom-row tile top 237: 7. Tile bottom 259.5 to box bottom 264: 4.5 | | Measured, thread-dark |
| Row centres (y) | strip 167.5, placeholder 197.5, checkbox row 224.8, bottom row 248.3. Box height 113 | | Measured, thread-dark |

The channel composer's placeholder size is the same (cap 9). The composer input line height is 22.5 at 100% (18 here), F `.c-basic_container--size_medium .c-texty_input_unstyled__container { max-height: calc(var(--max-lines) * 22.5px + 16px) }`, sourced.

### Thread side pane (normal layout, not in the shots)

| Item | Doc | 100% | Status |
|---|---|---|---|
| Default width | 320 | 400 | Derived: the shots' message pane is 570 at 100% and Slack's thread pane reads about 70% of it, rounded to 400. Slack's own constant lives in a lazy client chunk (not public). Replace on a signed-in client |
| Minimum width | 256 | 320 | Derived: a round value 80% of the default. Slack's own resizer default minimum is 180 (G `BaseResizer.defaultProps.min`), too narrow for a composer. The full strip is 319 wide at 80%, so the strip clips below the default; it is drawn disabled in phase 1 and may clip |
| Maximum width | 576 | 720 | Sourced for the ceiling: G `BaseResizer.defaultProps` is `min:180,max:720` for every Slack column resizer. The app also clamps so the message pane keeps its own minimum (derived: the shots' pane at the 735 window, 456.5) |
| Resize behaviour | drag edge, double click resets to the default, snaps to the default within 15, arrow keys move 10 | | Sourced: G `BaseResizer` (`onMouseDown` double click calls `onReset`, `calculateColumnWidth` snaps within 15, `onKeyDown` steps 10) |
| Resize hit area | 6.4 wide, centred on the pane edge, 1 visible line on hover | 8 | Sourced: F `.p-resizer { width: 8px }`, `:after { width: 1px }` |
| Header | height 35.2, padding x 12.8, bottom border 0.8 `otl-ter`, fill `ctr-sec`. Title "Thread" bold 12 (15 at 100%, line height 1.5). Channel label after it in `content-sec`, 10.4 (13 at 100%) | 44, padding 16, border 1 | Sourced: F `.p-flexpane_header` (padding 12px 16px, border-bottom 1px otl-ter), `.p-flexpane_header--thread_reply_view` (primary height 44px, title 15px bold, line height 1.5), `.p-threads_flexpane__header_channel_name` (13px, content-sec) |
| Composer margin in the pane | 9.6 above, 12.8 left and right | 12, 16 | Sourced: F `.p-message_input_roadblock--threads_flexpane` (margin 12px 16px), derived as the composer margin |
| Reply count separator row ("N replies") | height 19.2 (24), margin 6.4 top and bottom, count text 10.4 (13) `content-sec`, 9.6 gap (12) to the rule | | Sourced: F `.p-threads_flexpane__separator--panel` (height 24px, margin 8px 0), `__separator_count` (13px, content-sec, margin-right 12px) |

### Message hover toolbar

Slack's group holds quick reactions, Add reaction, Reply in thread, Forward, Save and More. D15 builds Add reaction, Reply in thread and More only.

| Item | Doc | 100% | Status |
|---|---|---|---|
| Group box | padding 3.2, radius 9.6, height 32, 3 buttons wide 83.2 | padding 4, radius 12, height 40, 3 buttons wide 104 | Sourced: F `.c-message_actions__group` (padding 4px, radius `--sk6-radius-xlarge` 12px, flex, no gap) |
| Button | 25.6 x 25.6, radius 9.6 (8 without the refresh: 6.4), glyph 14.4, colour #616061 | 32 x 32, glyph 18 | Sourced: F `.c-message_actions__button` (height 32px, radius large 8px or xlarge 12px with the refresh, font-size 18px, color #616061). Width 32: F `.c-icon_button` height = width = `--sk_button-size` (derived: icon button) |
| Button hover | fill #1d1c1d0a, glyph #1d1c1d | | Sourced: F `.c-message_actions__button:hover`. Dark: derived `hover_pane` overlay (#f8f8f814) and glyph `text_strong` |
| Border and shadow | light: 0.8 ring #1d1c1d21 plus 0 0.8 1.6 #0000000c, fill #fff. Dark: ring `otl-ter`, same drop shadow, fill `pane_bg_raised` (#212428) | ring 1, shadow 0 1px 2px | Light sourced: F `.c-message_actions__group` (`box-shadow: 0 0 0 1px #1d1c1d21, 0 1px 2px #0000000c; background: #fff`). Dark derived: Slack hard-codes the light values here; the dark ones follow the composer's fill and `otl-ter` |
| Offset from the row | top edge 12.8 above the row's top, right edge 13.6 in from the row's right | -16 top, 17 right | Sourced: F `.c-message__actions { position: absolute; top: -16px; right: 17px }`. For continuation rows with no header (`c-message--adjacent`) top is -28 (22.4 here), so the toolbar sits inside the previous row's space |
| Appears | at once on row hover or focus; the row fill is the hover token | | Sourced: F `.c-message_kit__actions .c-message__actions { display: inline-flex }`, no transition |
| Row hover fill | light #f2f2f2 (`surf-pry` over white), dark #272a2e | | Sourced: F `.c-message_kit__background--hovered { background-color: surf-pry }`. This replaces the derived light guess #f8f8f8 in the Aubergine table |
| Row gutter | padding 6.4 vertical, 16 horizontal | 8, 20 | Sourced: F (application css) `.p-message_pane_message__message .c-message_kit__gutter { padding: 8px 20px }` (the shots' 12.5 gutter is measured and wins) |

### Reaction pill

| Item | Doc | 100% | Status |
|---|---|---|---|
| Pill height | 19.5 | 24 | Measured (channel-dark: y 557 to 576.5) and sourced: F `.c-reaction { height: 24px }` |
| Padding x | 6.5 | 8 | Measured (channel-dark: pill x 323.5, emoji x 330) and sourced: F `padding-inline: 8px` |
| Emoji | 11.5 wide, 12 box | 15 | Measured (channel-dark: x 330 to 341.5) and sourced: F `.c-reaction .emoji-sizer { font-size: 15px }` |
| Count font | 9.6 (digit height 7), regular, bold when own, colour `text_strong` (#f8f8f8 dark measured) | 12 px (`micro`), line height 1 | Sourced: F `.c-reaction { font-size: 12px }`, `.c-reaction--reacted { font-weight: 700 }`. Digit height measured |
| Gap emoji to count | 3.2 | 4 | Sourced: F `gap: 4px`. Measured 4.5 including the digit's side bearing |
| Gap between pills | 4 measured (pill 1 ends 357, pill 2 starts 361), 3.2 sourced | 4 | Sourced: F `margin-right: 4px`, `margin-bottom: 4px` (8 px right with the refresh). The measured 4 is used, since 3.2 is outside the 0.5 tolerance |
| Radius | fully rounded | 9999 | Sourced: F |
| Reaction bar top margin | 6.4 above the bar. The measured 19.5 from the body ascender top to the pill top (message list table) wins | 8 | Sourced: F `.c-message .c-reaction_bar { margin: 8px 0 -5px }` |
| Fill (not own) | light #f2f2f2, dark #272a2e | | Measured (dark, channel-dark) and sourced: F `surf-pry` |
| Hover (not own) | transparent fill, outline 0.8 `otl-pry` (#7c7a7f light, #797c81 dark) | outline 1 | Sourced: F `.c-reaction:hover` |
| Pressed | scale 0.94 | | Sourced: F `.c-reaction:active` |
| Own, light | fill #e3f8ff, outline 0.8 #1264a3 (outside, no layout change), count and emoji text #1264a3 bold | outline 1 | Sourced: F `.c-reaction--reacted` (`base-hgl-1`, `content-hgl-1`, `box-shadow: 0 0 0 1px base-inv-hgl-1`) |
| Own, dark | fill #0a77a7, no outline, text #f8f8f8 bold | | Sourced: F `.sk-client-theme--dark .c-reaction--reacted` (`base-inv-hgl-1`, `content-pry`) |
| Add-reaction pill | 26 x 19.5, fill as a normal pill, smiley-plus glyph 16 wide (colour `content-pry` light, `content-ter` dark), hover outline `otl-pry` | 24 tall, padding 8, glyph 18 | Measured (channel-dark: x 361 to 387, glyph x 367.5 to 383.5) and sourced (F `.c-reaction_add`: 24 tall, padding 8, `.c-reaction_add__fg` colours). Shown only on hover of the message in Slack; D19 shows it at the end of a row that has reactions |

### Reaction tooltip

Wording and sizes from the client chunk `gantry-v2-async-client-boot-shared.188a79d6c7a01f59.min.js` (served from `https://a.slack-edge.com/bv1-13/`; look up `ReactionTip`) and the `c-tooltip__tip` rules in F.

| Item | Doc | 100% | Status |
|---|---|---|---|
| Wording | "Ana, Ben, and you reacted with :tada:"; "You (click to remove)" when it is only yours. At most 50 names (and you), then "and others". A name that is not cached loads on hover; until then it is counted ("and 1 other") | | Sourced. The counted others are ours |
| Box | padding 6.4 x 9.6, radius 6.4, at most 160 wide (320 with more than 9 reactions), 6.4 above the pill (below when there is no room), centred on it. Fill #1d1c1d light, #212428 dark; dark has a 1 px soft edge in `otl-pry` | 8 x 12, radius 8, 200 (400), 8 | Sourced |
| Text | bold 10.4 centred, line height 1.25; "reacted with" regular in `content-inv-sec` (#cbcccf light, #b9babd dark) | 13 | Sourced |
| Emoji tile | No tile: the emoji at 44.8 in a 44.8 square, 6.4 above the text. A custom emoji without an image has none | 56, 56, 8 | Ours, by choice: Slack draws it on a white tile (51.2 square, radius 3.2, 3.2 above the text) |
| Arrow | a square of 7.2 turned 45 degrees, centred on the pill | 9 | Sourced |

### "New" divider

| Item | Doc | 100% | Status |
|---|---|---|---|
| Label text | "New" | | Sourced: G `UnreadDivider` (`t("New")`). The shots have no divider |
| Line | 0.8 thick (1 at 100%), full width, colour #e01e5a light, #de4e2b dark (ours #e05837 in dark, to read at 4.5:1) | 1 | Derived from the thread variant, which Slack styles in public CSS: F `.p-threads_flexpane__separator_line__unread { border-top-color: #e01e5a }`, dark `.p-thread_separator_row_generic--dark` #de4e2b. The channel divider's own CSS is not public. This replaces the derived `new_messages_marker` guess |
| Label | font 9.6 (12 at 100%) bold, colour as the line, fill pane background (#fff light), radius 3.2, padding 1.6 3.2 3.2, line height 6.4 | 12 px, padding 2 4 4, radius 4, line height 8 | Derived from the same thread rules (`.p-threads_flexpane__unread_divider__label`) |
| Position | line runs from the left gutter to the label; label at the right end, 6.4 (8) from the pane's right edge; row sits between the previous message and the first unread one | | Derived: the component renders `<hr>` then the label span in a flex row (G), and the thread variant gives the rule `flex: 1` |
| Row height | 19.2 (24), margin 6.4 above and below | 24, 8 | Derived: F `.p-threads_flexpane__separator--panel` (height 24px, margin 8px 0), used as the same row |

### Inline edit field and buttons

| Item | Doc | 100% | Status |
|---|---|---|---|
| Row while editing | fill #f2c74433 (yellow 20%): over white #fcf4da, over #1a1d21 #453f28 | | Sourced: F `.c-message_kit__background--editing` |
| Field | the composer as a box: format strip on top, the field, then a bottom row with Aa and emoji on the left and Cancel and Save inside the box on the right. Plain border `composer_border`, radius 6.4, composer fill. No focus ring, no halo. It replaces the name line and the body text and starts at the avatar's top; sizes are in "Edit box in the message row" below | radius 8, ring none | Sourced: F `.c-wysiwyg_container.p-message_input__input_container_unstyled { border-radius: 8px }`, G `MessageEdit` (the composer's editor). Layout measured, see below |
| Text | 12 (15), line height 18 (22.5), as the body | | Sourced: F `.c-texty_input_unstyled__container` line height 22.5 |
| Buttons | Cancel left of Save inside the box, bottom right, gap 6.4 (8), each 21.6 tall (27 as measured), min width 44.8, label 10.4 bold (13), radius 3.2 (4). Padding x 9.6 as Slack's: with the shipped Lato Bold, "Cancel" is 31 wide (38.85 px) and the button comes out 63 wide as measured | 27 tall, min 56, padding 12, 13 px | Size measured, see below; style sourced below. The label "Save" for the edit buttons is not confirmed (Slack uses "Save Changes" in its settings dialogs, G); D16 keeps "Save" |
| Cancel | outline: fill `base-pry`, 0.8 border `otl-sec`, text `content-pry` bold; hover fill `base-sec` plus shadow 0 1px 3px #00000019 | | Sourced: F `.c-button--outline` |
| Save | primary: fill `base-inv-hgl-2` (#007a5a light, #177e56 dark, the `presence_active` token), text white bold; hover overlay `base-inv-hgl-2-hover` | | Sourced: F `.c-button--primary` |
| Disabled Save | not in D16 (empty save opens the delete confirm) | | |

### Edit box in the message row (measured, dark, official client)

Measured from one screenshot of the official client in dark mode, editing a message with one text line (kept out of git). Unit: pt at the app's 100% (avatar 36 pt, so 1.486 px per pt in the shot); the Doc column is that value over `ZOOM_SCALE` (1.25), what `z()` takes. x runs from the pane's left edge, y from the top of the pale band.

| Item | pt (100%) | Doc | Notes |
|---|---|---|---|
| Band | 132.6 tall | 106 | Fill `row_editing`, full pane width. Box top 8.4 below the band top, box bottom 8.4 above its bottom |
| Avatar | 36 x 36, left edge 15.8 from the pane's left, top level with the box top | 29 | The name and time line is gone: the box starts at the avatar's top |
| Avatar to box | 7.7 | 6.2 | Box right edge 16.5 from the pane's right |
| Box | 481 wide (pane 570 less 16 and 16 margins less avatar and gap), 115.7 tall with the strip shown and one line | 92.6 | Border 0.5, radius about 8, composer fill. No halo, no thick ring |
| Strip | icon centre 19.5 below the box top | 15.6 | As the composer strip |
| Text line | centre 57.9 below the box top | 46.3 | One line of 22.5 (`EDIT_LINE_H`, the composer field's line in Slack; the message body is 25) with 6.4 above and 5.6 below |
| Bottom row | centre 95.9 below the box top, 19.8 above its bottom | 76.7 | Left: "+" tile (22 x 22, 6.7 from the box's left), Aa, emoji. Right: Cancel and Save |
| Cancel | 63 x 27 | 50 x 21.6 | Outline, 8 left of Save |
| Save | 56 x 27, right edge 6.4 from the box's right, bottom 6.7 above its bottom | 44.8 x 21.6 | Primary green |
| Cancel and Save gap | 8 | 6.4 | |

### Delete confirm modal

Built by Slack as `ConfirmationModal` (G): Cancel (outline) and the primary action (danger), "Delete" focused on open, so Enter confirms.

| Item | Doc | 100% | Status |
|---|---|---|---|
| Width | 416 (fits down to the window minus 22.4 each side) | 520 max | Sourced: F `.c-sk-modal--fixed { width: 100%; max-width: 520px }`. Below a 640 wide viewport the max is 324 (`.c-sk-modal--responsive`), 259 here. At the app's 1200 default window use 416 |
| Fill, radius, shadow | fill `base-pry` (#fff, #1a1d21), radius 6.4, ring 0.8 #1d1c1d21 plus 0 14.4 38.4 #00000059 (#0000001a with the refresh) | radius 8, 0 18px 48px | Sourced: F `.c-sk-modal` |
| Padding | 22.4 left and right (inset), title top 16, footer 19.2 top and bottom | 28, 20, 24 | Sourced: F `--sk_modal-inset: 28px`, `.c-sk-modal_title_bar { padding: 20px 28px }` (12 bottom with the refresh), `.c-sk-modal_footer { padding: 24px 28px }` |
| Title | "Delete message", 17.6 (22 at 100%, 18 in a narrow window), weight 900, line height 1.25, `content-pry` | 22 | Sourced: F `.c-sk-modal_title_bar__text h1:only-child`, string from G. |
| Body | "Are you sure you want to delete this message? This cannot be undone.", 12 (15), regular, line height 18 (22.5), `content-pry`, 22.4 side padding | 15 px | Sourced: F `.c-sk-modal_content_section` (padding 0 28px), G text. Slack also shows a preview of the message under the body, margin-top 16 (12.8). D16 leaves it out |
| Footer | right aligned, buttons 6.4 apart (9.6, 12 at 100%) | gap 8 (refresh) or 12 | Sourced: F `.c-sk-modal_footer_actions>* { margin-right: 12px }` (8 with the refresh) |
| Buttons | 28.8 tall (36), min width 64 (80), padding x 9.6, label 12 (15) bold, radius 6.4 (8) | 36 tall, min 80, 15 px | Sourced: F `.c-button--medium` |
| Cancel | outline: fill `base-sec` in the footer with the refresh (else `base-pry`), 0.8 border `otl-sec` (`otl-ter` with the refresh), text `content-pry` bold | | Sourced: F `.c-button--outline`, `.c-sk-modal_footer .c-button--outline` |
| Delete | danger: fill `base-inv-imp` (#e01e5a light, #d3305d dark), text white bold; hover overlay `base-inv-imp-hover` | | Sourced: F `.c-button--danger` |
| Scrim | `base-overlay` (#1d1c1db3 light, #10121499 dark), fades in over 80 ms linear. The app's motion rule says the modal appears at once, so the scrim does too | | Sourced: F `.c-sk-overlay:before` (the 80 ms is Slack's, not used) |

### Preferences modal (derived)

Slack's Preferences window was not measured. Sizes are derived, in plain points (not scaled by `z`), like the quick switcher. Left nav with "Appearance", "Notifications" and, last, "Advanced". Cmd+, opens the section shown last in the run.

| Item | Value | Status |
|---|---|---|
| Surface | 860 x 620, never larger than the window less 8 all round, radius 10, ring `popup_ring`, shadow as the switcher | Derived |
| Header | 56 tall, title 17.6 weight 900, close button 22.4 with the 12 glyph, 1 px divider under it | Derived (title and button as the delete confirm and thread pane) |
| Left nav | 180 wide, `pane_bg_raised`, 12 padding, row 32 tall, radius 6, selected row `accent_blue` with white bold text | Derived |
| Content | 24 padding, headings 15 bold, labels 13 | Derived |
| Preset tile | 108 wide, 12 gap, 5 per row at full size, 4 at the smallest window; preview 56 tall, radius 6, frame strip 28 wide then the sidebar colour with two text bars and a selected bar (6 tall, 8 apart, inset 10), dark values in dark; name under it; selected: 2 ring `accent_blue` | Derived |
| Section order | Colour mode, Zoom, Themes (one theme switch, preset, custom and previous tiles), Custom theme | Derived |
| Custom theme row | name (110 wide), colour well 32 x 32 (opens the picker), hex field 140 x 32: radius 6, 1 border `border_strong`, 2 `danger` with "Use six hex digits, like #4a154b." under it while the text is no colour. Then the sidebar switch (custom theme only), "Copy theme", and the import field (up to 320 wide) with "Apply" | Derived |
| Colour picker | popover under the well: square 306 x 170, hue strip, the 12 swatches in one row | Derived |
| Zoom | out, percentage (48 wide), in, "Reset": buttons 32 tall, radius 6, 1 border `border_strong`, 8 gap; disabled when there is no step left | Derived |

### Emoji picker popover

| Item | Doc | 100% | Status |
|---|---|---|---|
| Size | 288.8 wide, 326.4 tall for the list plus search (reaction picker 349 tall, message picker 315 tall), plus a 48 footer, always present | 361 x 408 (436 and 394), footer 60 | Sourced: F `.c-menu.p-emoji_picker { width: 361px }`, `.p-emoji_picker__content` (min and max height 408px; `--reaction-height-without-cta` 436px; `--message-height-without-cta` 394px), `.p-emoji_picker__footer { min-height: 60px }`. Max height `100vh - 200px` |
| Box | radius 4.8, fill `ctr-sec` (#f8f8f8 light, #212428 dark), ring 0.8 #1d1c1d21 plus 0 3.2 9.6 #00000014 | radius 6, 0 4px 12px | Sourced: F `.c-menu.p-emoji_picker` |
| Search field | 28.8 tall, radius 6.4, border 0.8 `otl-pry`, text 12 (15), padding 3.2 9.6, left icon at x 19.6 (24.5), placeholder `content-ter`; container padding 11.2 top (14), 14 sides (17.5), 5.6 bottom (7). Focus: ring 0.8 `accent_blue` plus halo | 36 tall, radius 8, font 15 | Sourced: F `input.c-input_text.p-emoji_picker__input { height: 36px }`, `.c-input_text`, `.p-emoji_picker__input_container { padding: 14px 17.5px 7px }`, `.p-emoji_picker__icon_search { left: 24.5px }` |
| Grid cell | 28.8 x 25.6, 0.8 gap right, radius 4.8, emoji 16 (20), centred; hover and keyboard fill #9bdf58b3 (the default skin tone index; derived for the app as `hover_pane` since Slack's tint is a yellow-green accent) | 36 x 32, margin 0 1 -1 0, emoji 20 | Sourced: F `.p-emoji_picker__list_item` (width 36px, height 32px, radius 6px, font-size 20px, margin 0 1px -1px 0), `[data-color-index="0"]:hover { background: #9bdf58b3 }` |
| Columns | 9 | | Derived: list width 361 minus 8 left padding, 4 scroller border and an 8 scrollbar is about 341, over 37 per cell gives 9.2, so 9 (F `.p-emoji_picker__list { padding: 0 0 0 8px }`) |
| Section header | category name 10.4 (13) bold `content-sec`, one grid row tall (26.4, so the virtualized grid has uniform rows) | | Derived, not in the public CSS (not measured) |
| Tab row | one 25.6 x 28.8 tab per section (icon 14.4, radius 4.8, hover as a cell; the tab of the section at the top of the grid keeps the hover fill), under the search field, inset 14 (17.5); a tab scrolls its section header to the top (instant, no animation) | 36 x 36, icon 18 | Derived, not measured: Slack's category bar sits in the lazy client chunks. Tab width 25.6 so ten tabs fit the 260.8 inside the inset; height is the search field's 28.8 |
| Footer | 48 tall (60), 0.8 `divider` rule on top, inset 14, the hovered emoji at 16 and its `:name:` at 12 `content-sec`; empty until a cell is hovered. Added below the 326.4 list | 60 | Sourced height: F `.p-emoji_picker__footer { min-height: 60px }`. Content derived (not measured) |
| Scrollbar | overlay thumb 6 wide (as the message list) | 8 | Sourced: F `::-webkit-scrollbar { width: 8px }` |

### GIF picker

The popover of the emoji picker, opened from a composer, with a row of tabs on top. "Sourced" is the public client CSS; the look was checked against the official client.

| Item | Doc | 100% | Status |
|---|---|---|---|
| Tabs Emoji and GIFs | 40 tall, icon and a 12 bold label, underline on the active one | 50 tall, label 15 | Sourced |
| Search field | the emoji picker's, in 9.6 padding, "Search all GIFs on Giphy" | padding 12 | Sourced |
| Grid | 3 equal columns, tiles 80 tall, gap 9.6, radius 6.4, 1 px edge, the GIF covers the tile, 70% opacity on hover | tile 100 tall, row pitch 112, radius 8 | Sourced |
| Height | the emoji picker's, list and footer together | 394 to 468 | Derived |
| Nothing found | "No GIFs to show", "You've stumped the GIF search. Impressive.", "Clear Search" | | Sourced |
| Picked GIF | a square thumbnail in the composer's strip (72, as a picture file), its X always shown | about 62 | Derived |

The "+" menu's GIF item and `/gif [search]` open it too. The item is disabled in the New message pane, which has no conversation yet, and next to attached files. Enter in the search picks the first GIF it found. All three ways in are hidden when the workspace has GIFs off, and `/gif` is the workspace's when it has a command of that name.

### Composer send button

| Item | Doc | 100% | Status |
|---|---|---|---|
| Size | 22.4 x 22.4, radius 3.2, glyph 11 wide at 80% | 28 x 28, radius 4 | Sourced: F `.c-wysiwyg_container .c-wysiwyg_container__button`. Glyph measured (thread-dark, 11 wide) |
| Enabled | fill #007a5a, glyph white; hover #148567 | | Sourced: F `.c-wysiwyg_container__button--send` (`--TextyTheme-send-bg, #007a5a`, `--TextyTheme-send-bg-hover, #148567`, fg `constants-white`). Same in both modes (no dark override in F) |
| Disabled | no fill, no tile, glyph only: light #1d1c1db3 at 30% opacity, dark #797c81 measured (thread-dark) | | Sourced for light: F (`background: unset; color: #1d1c1db3; opacity: .3; pointer-events: none`). Dark measured. For a text-style send button F gives fill `base-ter`, text `content-sec` |
| Send-options chevron | 6 wide at 80%, inside the same green block as the send glyph (split button: thin lighter divider, white chevron; disabled: same colour as the glyph) | | Measured (thread-dark). Built in phase 7 as its own click target |

### Connection banner

| Item | Doc | 100% | Status |
|---|---|---|---|
| Slack's banner family | min height 38.4, text margin 9.6, bold, centred | min 48, margin 12 | Sourced: F `.c-banner` (`min-height: 48px`, `.c-banner__text { margin: 12px }`). Variants: `--warning` fill `base-inv-hgl-3` (#f1b900 light, #7e5800 dark, text `content-pry`), `--urgent` `base-inv-imp`, `--neutral` `base-inv-pry`. Which variant the offline banner uses is not findable without a session (its component is in a lazy chunk) |
| Phase 1 "Connecting to Slack" | keep the existing app banner: fill `highlight_yellow`, text `text_body` 10.5 pt, vertical padding 4 (at the 100% build), a "Try again" button only for errors | | Derived: D21 says slim and existing style. The existing banner is shorter than Slack's 48 on purpose. The warning variant is the closest Slack match for the colour |

## Colours: Casper's theme (from the shots)

Sidebar, rail and title bar belong to the user theme (purple frame with a green selected row, window gradient on). Pane colours are Slack's own and match the default tokens.

| Role | Light | Dark |
|---|---|---|
| Frame (rail, title bar) top | #5f1f66 | #421347 |
| Frame bottom (gradient to green) | #26370a | #162105 |
| Sidebar fill top | #efe9ef | #211325 |
| Sidebar fill bottom | #ebebe9 | #171615 |
| Sidebar text | #5e345e | #bda9c3 |
| Sidebar unread (bold) text | #39063a | #f8f8f8 |
| Selected row fill | #40600a | #47680d |
| Selected row text | #f4ffdb | #eaf5d0 |
| Sidebar field fill | #fdfdfd | #17131b |
| Sidebar divider rule | #dad4db | #38293c |
| Rail selected tile | #835389 | #6b4770 |
| Count badge / "Unread mentions" pill fill | #83388a | #cfa1de |
| Badge / pill text | #f9edff | #200221 |
| Title bar search fill | #6e5967 | #665862 |
| Tab underline | #83388a | #e3ceeb |

The frame gradient runs top to bottom across the full window height. The sidebar fill is the frame colour under a 90% white overlay in light (checked: white at 0.9 over #5f1f66 gives #efe9f0), and a darkening overlay in dark.

## Colours: pane (measured, both modes)

| Role | Light | Dark | Slack token it matches |
|---|---|---|---|
| Pane background | #ffffff | #1a1d21 | `base-pry` |
| Message body text | #1d1c1d | #d1d2d3 | light `content-pry`; dark has no token, value measured and seen in public Slack dark themes |
| Names, titles, active tab (strong) | #1d1c1d | #f8f8f8 | `content-pry` |
| Secondary text (file title, tab, icons) | #454447 | #b9babd | `content-sec` |
| Timestamp | #616061 | #ababad | measured, between `content-sec` and `content-ter` |
| Placeholder | #5d5d5d | #9b9b9b | `content-ter` (#5e5d60, #9a9b9e) |
| Message hover | not in the shot | #272a2e | dark = `surf-pry` (#f8f8f8 at 6%) |
| Reaction pill fill | #f2f2f2 | #272a2e | `surf-pry` |
| Hairline divider (tab strip) | #ededed | #35373b | `otl-ter` |
| Composer border | #b6b6b7 | #797c81 | `otl-sec`, `otl-pry` |
| Composer fill | #ffffff (strip #f8f8f8) | #212428 | `base-sec`, `base-ter` |
| Day pill border | #e1e1e1 | #404246 | measured |
| Presence dot (active) | #2bac76 | green | see Aubergine table |

## Default theme: Aubergine

This is the default theme. The other presets turn the sidebar, rail, frame, tab underline and badge values to their own hue, in dark too (`slack-themes.md`).

What T6 ships: one token per row, one value per mode. "Sourced" values come from Slack's own CSS or help pages. "Derived" values are the best estimate and say how.

Source A = `https://a.slack-edge.com/bv1-13/rollup-style-slack-kit-legacy-adapters.63b2a5028ff7b7ae.min.css` (light `:root` block, `--dt_color-*` design tokens, and the `aubergine-*` ramp). Source B = `https://a.slack-edge.com/bv1-13/rollup-style-plastic.8db7be83cce4c4ea.min.css` (`.sk-client-theme--dark` block, same token names). The hashed file names change with releases: look the tokens up by name. Both are linked from `https://app.slack.com/client/`. Source C = `https://github.com/sachinh19/slack-themes` (README lists Slack's built-in theme strings). Source D = `https://github.com/feeltheajf/mattermost-theme-aubergine` (Slack's dark Aubergine colours as a JSON theme). Source E = `https://slack.com/help/articles/205166337-Change-your-Slack-theme` (themes, window gradient, darker sidebars).

| Token | Light | Dark | Status and source |
|---|---|---|---|
| `pane_bg` | #ffffff | #1a1d21 | Sourced: A/B `base-pry`; dark also D `centerChannelBg` (#1b1d21, one step off) and measured #1a1d21 |
| `pane_bg_raised` (composer fill, cards) | #f8f8f8 | #212428 | Sourced: A/B `base-sec` (light), `base-ter` / `ctr-pry` (dark). Matches the shots |
| `text_body` | #1d1c1d | #d1d2d3 | Light sourced (A `content-pry`, brand black). Dark: not a token, sourced from D `centerChannelColor` and measured |
| `text_strong` | #1d1c1d | #f8f8f8 | Sourced: A/B `content-pry` |
| `text_secondary` | #454447 | #b9babd | Sourced: A/B `content-sec` |
| `text_tertiary` (placeholder, timestamp) | #5e5d60 | #9a9b9e | Sourced: A/B `content-ter` |
| `text_selection` (selected message text) | #1264a3 at 30% | #2ba5ce at 30% | Derived: the app's own tint of `link`. Rune's is white at 20%, invisible in light |
| `border_strong` (composer) | #5e5d6073 | #797c81 | Sourced: A `otl-sec`, B `otl-pry` |
| `divider` | #5e5d6021 | #797c814d | Sourced: A/B `otl-ter` (alpha over the pane) |
| `hover` (message) | #f8f8f8 | #f8f8f80f over pane = #272a2e | Dark sourced (B `surf-pry`, matches the shot). Light derived: the token `surf-pry` gives #f2f2f2 but Slack's light hover reads lighter, so #f8f8f8 (`base-sec`) was the guess. Now sourced: F `.c-message_kit__background--hovered` is `surf-pry`, #f2f2f2 over white (Phase 1 reference numbers) |
| `hover_pressed` | #4544470f / #45444721 | #f8f8f814 / #f8f8f82e | Sourced: A/B `base-pry-hover`, `base-pry-pressed` (for buttons) |
| `hover_sidebar` (sidebar row hover overlay) | #39063a21 | #efe1f514 | Sourced for the palette, derived for the use: A/B `plt-aubergine-hover` (`aubergine-100` at 13% in light, at 8% in dark). Slack's own sidebar hover token is not published |
| `hover_pane` (button hover overlay in the pane) | #4544470f | #f8f8f814 | Sourced: A/B `base-pry-hover` |
| `hover_accent` (primary button hover overlay) | #122a5921 | #d8eef614 | Sourced: A/B `base-inv-hgl-1-hover` (the accent blue is `base-inv-hgl-1`) |
| `hover_rail` (rail item hover overlay) | #ffffff26 | #ffffff26 | Derived: white at 15%, between nothing and the 25% selected tile. Not published |
| Link hover | underline in the link colour | same | Slack's links have no underline at rest and underline on hover. Not measured on a current client |
| `link` | #1264a3 | #2ba5ce | Sourced: A/B `content-hgl-1` |
| `accent_blue` (primary button and other blue fills) | #1264a3 | #0a77a7 | Sourced: A/B `base-inv-hgl-1` |
| `focus_ring` (keyboard ring in the pane, popups and modals) | #1264a3 | #66c1df | Ours: 3:1 on every ground it lies on |
| `presence_active` | #007a5a | #177e56 | Sourced: A/B `base-inv-hgl-2`. The 2019 default theme string uses #2bac76 (C) |
| `danger` (error text and marks) | #d51c55 | #e17190 | Ours, to read at 4.5:1. Slack: #e01e5a and #d3305d, A/B `base-inv-imp` |
| `danger_fill` (red fills under white text, count pills) | #e01e5a | #d3305d | Sourced: A/B `base-inv-imp` |
| `highlight_yellow` (mention highlight in message) | #fffae0 | #2f1e00 | Sourced: A/B `base-hgl-3` (the dark value is also the channel-icon tile fill in the shot) |
| `new_messages_marker` | #cd2553 | #de4e2a | Superseded: sourced #e01e5a (light) and #de4e2b (dark) from the thread "New" separator in F, see Phase 1 reference numbers. Earlier guess: C mention badge colour (light), D `newMessageSeparator` (dark) |
| `frame` (rail, title bar) | #611f69 | #431349 | Derived: A `aubergine-80` (light) and B dark `aubergine-10`. The shots' frame top (#5f1f66, #421347) matches within 1 per channel. Solid, no gradient (the gradient is a theme preference, E) |
| `sidebar_bg` | #efe9f0 | #211325 | Derived. Light: white 90% over `frame` (shots: #efe9ef). Dark: measured on the shots at the frame top, since the darkening overlay is not published |
| `sidebar_text` | #5e345e | #bda9c3 | Measured on the shots. Not published. Light is about `aubergine-100` (#39063a) at 80%; dark is about B `aubergine-80` (#d8bae1) dimmed |
| `sidebar_text_unread` | #39063a | #f8f8f8 | Light sourced: A `aubergine-100`. Dark: B `content-pry` |
| `sidebar_selected_bg` | #1164a3 | #1268a9 | Unsourced for the current client (dark is ours, for 3:1 on the sidebar). Derived from the long-standing Aubergine "Active Item" value (C, #1164A3). The shots' green is the user's theme |
| `sidebar_selected_text` | #ffffff | #ffffff | Same source as above (C "Active Item Text") |
| `rail_selected_tile` | #ffffff at 25% over `frame` | #ffffff at 25% over `frame` | Derived: the shots' tile (#835389 over #5f1f66-ish, #6b4770 over #421347) is about 20 to 25% white over the frame. Not published |
| `badge_bg` (letter avatars, the Activity thread icon, loading shapes; count pills are `count_bg`, red like `danger`) | #83388a | #cfa1de | Derived. Both equal the Slack ramp exactly (A `aubergine-70`; B dark `aubergine-70`), so they come from the Aubergine palette and not a custom pick. |
| `badge_text` | #f9edff | #200221 | Derived, same reason: A `aubergine-0`, B dark `aubergine-0` |
| `tab_underline` | #83388a | #e3ceeb | Derived, same reason: A `aubergine-70`, B dark `aubergine-90` |
| `scrim` | #1d1c1db3 | #10121499 | Sourced: A/B `base-overlay` |

### Disabled controls

Source B (`https://a.slack-edge.com/bv1-13/rollup-style-plastic.8db7be83cce4c4ea.min.css`, selectors looked up by name) styles disabled controls with a dimmed opacity, not a colour, the same in both modes: `.c-tabs__tab.c-tabs__tab--disabled{cursor:not-allowed;opacity:.67;filter:grayscale()}`, `.ts_toggle.disabled{opacity:.5}`, `.btn_attachment:disabled .emoji-outer{opacity:.4}`; disabled menu items use text at 70% (`.menu ul li.disabled a{color:#1d1c1db3;cursor:default}`). Slack publishes no `--dt_color-*` disabled token in A or B.

| Token | Light | Dark | Status and source |
|---|---|---|---|
| `DISABLED_OPACITY` (text, icons, tiles on the pane, rail and sidebar) | 0.67 | 0.67 | Derived: the navigation-tab value in B (`c-tabs__tab--disabled`), the closest match to a rail or sidebar item. Applied to the whole control, so the fill dims with its text. The grayscale filter is skipped (our rail is white on aubergine) and the cursor is the arrow by Casper's ruling, not Slack's not-allowed |

Ramp for reuse (A light / B dark): `aubergine-0` #f9edff / #200221, `-10` #f4daff / #431349, `-60` #a350af / #bc80ce, `-70` #83388a / #cfa1de, `-80` #611f69 / #d8bae1, `-90` #4a154b / #e3ceeb, `-100` #39063a / #efe1f5. Brand aubergine #4a154b (A `brand-core-aubergine`).

Legacy 10 colour theme string for Slack's built-in "Aubergine" (C), in the order column background, menu hover background, active item, active item text, hover item, text, active presence, mention badge, top nav background, top nav text:
`#3F0E40,#350d36,#1164A3,#FFFFFF,#350D36,#FFFFFF,#2BAC76,#CD2553,#350d36,#FFFFFF`. The field names are the order theme-sharing tools use. Slack's help page (E) does not list them, so treat them as unconfirmed.

Not sourceable without a signed-in client: the exact current sidebar overlay, the default selected-row colour and whether the default window gradient is on.

## Current layout (sourced structure)

- Workspace rail on the far left. The help centre calls it the workspace switcher plus navigation bar: the navigation bar holds tabs like Home, Activity and To-dos, and items you hide appear under More. The shots also show DMs, Files, Slackbot and Agents & tools. `https://slack.com/help/articles/212596808-Adjust-your-sidebar-preferences`
- Home tab sidebar: sections hold channels and direct messages. Right-click the sidebar for icons only or icons and text. Drag the edge to resize. Same URL.
- Sidebar top group and sections as listed under Sidebar above: Unreads (shown as "Unread messages"), Threads, Huddles, Drafts & sent, Saved or Starred, Channels, Direct messages. Which top items show is a preference. `https://slack.com/help/articles/212596808-Adjust-your-sidebar-preferences`, `https://slack.com/help/articles/115000769927-Use-threads-to-organize-discussions`, `https://slack.com/help/articles/226410907-View-all-your-unread-messages`
- A bold channel or DM in the sidebar means unread messages. `https://slack.com/help/articles/201457107-Send-schedule-and-draft-messages`
- Thread: replying opens the thread beside the conversation, and a thread can be opened in its own window. "Hide the right sidebar" (Cmd .) names the panel. `https://slack.com/help/articles/115000769927-Use-threads-to-organize-discussions`, `https://slack.com/help/articles/201374536-Slack-keyboard-shortcuts`
- Composer: a message field with a formatting strip (bold, italic, underline, strikethrough, link, lists, quote, code, code block), then attach, emoji, mention, video clip, voice clip, shortcuts and send. The strip and the shortcuts list are in `https://slack.com/help/articles/201374536-Slack-keyboard-shortcuts` (Format messages) and are visible in the shots.
- Slack web CSS: Slack's client loads its tokens from `a.slack-edge.com` (sources A and B above), including radii (`--dt_static_radius-*`: 2, 4, 8, 10, 12, 16, 20) and spacing (`--dt_space-*`, 4 px steps). At 80% zoom, radius 8 gives 6.4, which matches the measured 6.

## Phase 7 reference (derived)

Numbers are px at 100% zoom, x horizontal, y vertical. At the 80% capture zoom multiply by 0.8. Status: Measured (source named: F = Slack client CSS bv1-13 `client-boot-styles`, CL = clack audits and code) or Derived (computed from other rows or the sections above, not seen in Slack).

### Composer file preview strip and upload progress

| Item | 100% | Status |
|---|---|---|
| Pending thumbnail | radius 4 (8 in the flex gallery), cover fit, 50% opacity while pending (ours 74%, so text stays readable) | Measured: F `.c-pending_files__thumbnail`, `--pending` |
| Gallery cell | max width 354 in the mixed v3 grid | Measured: F `.c-file_gallery__mixed_file_format--v3` |
| Strip tile | 72 x 72 thumb, 8 gap, 12 padding in the composer, remove button 20 at top right | Derived (Slack's tile size is in lazy chunks) |
| Progress | 3 tall bar under the tile, `accent_blue`, width = bytes sent / length, no animation | Derived; Slack gives no server progress |
| Failed | tile outlined 1 `danger`, retry and remove buttons | Derived |

### Unfurl attachment

| Item | 100% | Status |
|---|---|---|
| Card | max width 600, margin 0 0 8, flex row (border then body); full card 716 | Measured: F `.c-message_attachment`, `--full_card` |
| Left border | 4 wide, radius 8, `color` or `base-ter` | Measured: F `.c-message_attachment__border` |
| Body | padding 0 12, 15 px / 1.5 | Measured: F `.c-message_attachment__body` |
| Text limit | 700 characters or 5 lines, then "Show more" | Measured: CL EMBEDS |
| Image | contain inside 360 x 360, floored, 5 above | Measured: CL EMBEDS |
| Thumb | 80 on the right (`thumb_url` alone) | Measured: CL EMBEDS |
| Image card | max width 358 | Measured: F `.c-message_attachment__body--image_card` |
| Pretext gap | 8 above the card | Measured: F `.c-message_attachment__pretext + .c-message_attachment` |
| Author row, title, footer | icon 16 then name 15 bold; title 15 bold link colour; footer 13 `content-sec`, icon 16 | Derived (message row type scale) |

### Picture preview (GIF picker and picture-only attachments)

Measured from one shot of ours next to Slack's, the same GIF, scaled by the avatar (61 px in the shot, 29 doc units, so 2.10 shot px per unit). Numbers only; derived values say so.

| Item | Shot px | Doc units | Status |
|---|---|---|---|
| Slack image box | 339 x 253 (border to border) | 161 x 120 | Measured |
| Our image box before | 423 x 318 | 201 x 151 | Measured |
| Slack to ours, both sides | 0.80 | 0.80 | Measured; matches the 80% zoom of the doc |
| Slack card | no bar, no card | | Measured |
| Our bar before | 6 wide, x 122 to 128 | 2.9 | Measured |
| Title | regular, muted grey (about 154 of 255 on dark), x 1475 = the name's x, cap height 15 | cap 7.1 | Measured |
| Caret | solid triangle pointing down, 10.5 wide x 6 tall, starts 22 right of the title's end | 5.0 x 2.9, gap 10.5 | Measured |
| Title baseline to image top | 20 | 9.5 | Measured |
| Avatar bottom to image top | 25 | 11.9 | Measured |

Size rule (derived, we have no raw message of Slack's picker): the image is drawn at its reported px size times 0.8 doc units per px (reported size at 100% zoom, 1 px = 1 px), contained in 288 units (360 px at 100%) and never enlarged. Our old code drew the reported px as units, which is why ours was 1.25 times Slack's: the shot fits a reported size of 200 x 150 (ours 201 x 151 units, Slack 161 x 120 units). An unsized image keeps the fixed 288 x 160 box and does not open in the viewer.

Fold: the caret folds the image and keeps the title; the caret turns 90 degrees folded. Click on the image opens the viewer. A picture without a title gets a muted "Image" line for its caret (derived: Slack shows the file size there, which we do not read); its label names the alt text. In a card, the caret sits after the card's title (or an image block's own title) and folds only the image. `/collapse` folds every picture and video of the open conversation (derived: also ones that arrive later; a playing video pauses) and `/expand` opens them; a caret still flips one picture. Kept while the app runs.

Uploaded image files draw the same line: the file's name in muted text and the caret above the image, which the caret folds. Several image files in one message: nothing documented for Slack, so one line "N images" with one caret folds all of them (our choice). A file card (PDF, zip) has no title line.

### Profile popover

| Item | 100% | Status |
|---|---|---|
| Width | 300 | Derived (no source for the card) |
| Avatar | full width square on top, radius 8 | Derived |
| Name, title | name 18 weight 900, title 15 `content-sec` | Derived |
| Status row | emoji 20 x 20, margin-top 6, then text 15 | Measured: F `.c-custom_status__emoji_in_member_profile` |
| Buttons | 36 tall, 8 gap, radius 8 | Derived (as the delete confirm buttons) |

### Set-status modal

| Item | 100% | Status |
|---|---|---|
| Surface | width 520 max, radius 8, padding 28 sides | Measured: as the delete confirm (F `.c-sk-modal`) |
| Title | "Set a status", 22 weight 900 | Measured: as the delete confirm title |
| Input | 44 tall, radius 8, emoji button 28 at left, text 15 | Derived (CL: 44 tall) |
| Preset rows | 40 tall, emoji 20, text 15, duration `content-sec` | Derived |
| Clear-after select | 44 tall, full width | Derived (CL: 44 tall) |
| Footer | Clear status left, Cancel and Save right, buttons as the delete confirm | Derived |

### Pinned list popover

| Item | 100% | Status |
|---|---|---|
| Size | 400 wide, max 480 tall, scrolls | Derived |
| Row header | 28 tall (sender, time), padding right 12, text one line with ellipsis, file pills radius 12 | Measured: F `.p-pinned_message_header`, `.p-pinned_message`, `.p-pinned_message_text` |
| Row padding | 12 y, 16 x | Derived |
| Title | "Pinned" 15 bold, 48 tall | Derived |

### Bookmarks bar

| Item | 100% | Status |
|---|---|---|
| Bar | 44 tall (banners shift down 44 when open; Slack animates 0.2 s linear, the app does not) | Measured: F `.p-message_pane__banners_with_bookmarks_bar--open { top: 44px }` |
| Pins button | followed by a 1 x 16 divider, 12 margin x | Measured: F `.p-bookmarks_bar__pins_popover_button_wrapper:before` |
| Chip | 28 tall, radius 6, 8 gap, emoji or favicon 16, title 13 | Derived |
| Overflow | "More" menu at the right | Derived |

### Forward modal

| Item | 100% | Status |
|---|---|---|
| Surface | width 520, radius 8, footer padding 24 / 28 | Measured: CL `popups/modal.go` default 520, F `.c-sk-modal` |
| Destination field | 44 tall, chip avatar 20 | Derived (CL: avatar 20) |
| Note field | min 72 tall | Derived |
| Message preview | the unfurl card (border 4, padding 12) | Derived |
| Footer | Cancel, Forward (primary) | Derived |

### Send-button menu and custom schedule modal

| Item | 100% | Status |
|---|---|---|
| Menu | width 260, header "Schedule message", rows, separator, "Custom time" | Measured: CL `schedule_menu.go` |
| Row | 36 tall, 15 px, one left-aligned label ("Monday at 9:00") | Derived |
| Dialog | width 520; header 18 / 24 weight 900 over "Time zone: ..." 13 / 18 at 70% | Measured: CL `schedule_picker.go` |
| Date and time row | date 60%, 12 gap, time 40%, quarter hour steps | Measured: CL `schedule_picker.go` |
| Radio text | 15 bold, subtext 13 / 1.38 at 70%, 8 below each | Measured: F `.p-schedule_message__radio_button*` |
| Limits | 5 minutes to 120 days ahead; Schedule off outside | Measured: CL |

### Scheduled messages list

| Item | 100% | Status |
|---|---|---|
| Row | min 72 tall, padding 12 x 20, message row with "Scheduled for {date}" 13 `content-sec` above | Derived |
| Actions | edit, reschedule, delete icons 28, on hover | Derived |
| Empty state | centred 15 `content-sec` | Derived |

### Status emoji size next to names

| Item | 100% | Status |
|---|---|---|
| Next to a name | emoji 16 (1rem), margin-left 8 | Measured: F `.c-custom_status`, `.emoji-sizer` |
| Sidebar | margin-left 0 | Measured: F `.p-channel_sidebar__custom_status.c-custom_status` |
| Dense sender | 1 border 13% foreground, radius 5, padding 1 x 2 | Measured: F `.c-message_kit__sender--dense .c-custom_status` |
| Profile | 20 x 20 | Measured: F `.c-custom_status__emoji_in_member_profile` |

## Phase 8 reference (derived)

Numbers are px at 100% zoom, x horizontal, y vertical. At the 80% capture zoom multiply by 0.8. Status: Measured (source named: F = Slack client CSS bv1-13 `application` and `modern.vendor` (the `client-boot-styles` sheet was not reachable), CL = clack audits and code (`some-du6e/clack` `docs/{COMPOSER,CHANNELS,PREFS,MESSAGES}-AUDIT.md`, `AUTOCOMPLETE-RULES.md`, `internal/ui/popups`, `internal/ui/views/details.go`), H = slack.com help article) or Derived (computed from other rows or recalled, not seen in a source we could re-read).

### Composer autocomplete popover (`@`, `#`, `:`, `/`)

| Item | Value | Status |
|---|---|---|
| Position | above the composer box, one popover for all four kinds; Slack anchors it to the composer's left edge, not the caret. The app anchors it left aligned with the box, 4 above its top | Derived (CL draws it at the box; no anchor rule in F) |
| Container | radius 6, fill `ctr-sec` (#f8f8f8 light), ring 0 0 0 1 #1d1c1d21 plus 0 4 12 #0000001a, overflow hidden, column flex | Measured: F `.c-texty_autocomplete` |
| Width | 420 min, 540 max (`/` menu: 450 min, 575 max, radius 8) | Measured: F `.c-texty_autocomplete`, `.p-slash_commands_autocomplete_menu` |
| Height | max 220 (`/`: 262 max, auto), body padding 8 0, scrolls; 220 less 16 padding leaves 6 rows of 32 and a half row | Measured: F `.c-texty_autocomplete__body`; the row count is Derived |
| Row | 32 tall, padding 0 16 (list entity inside), line 1.4rem, cursor pointer | Measured: F `.c-texty_autocomplete__result`, `.c-base_list_entity` |
| Selected row | text white, fill `base-inv-hgl-1` (#1264a3 light); emoji match highlight #0b4c8c on #f2c744 | Measured: F `--selected`, CL COMPOSER-AUDIT |
| Help bar | 32 tall, 12 px `content-sec`, 1 bottom rule #1d1c1d21, padding 0 20: "↑ ↓ to navigate", "↵ to select", "esc to dismiss", items 16 apart. Offline: "No connection. Some results may not be available." | Measured: F `.c-texty_autocomplete__help`, CL |
| Person | avatar 20 (as the member entity), bold display name, then real name in `content-sec` 13, presence dot, status emoji 16; context label "Not in channel" (13, `content-sec`) when the person is not a member | Derived: CL names the MediumMemberEntity and its label; the sizes are the sidebar's entity sizes |
| User group, keyword | group: name and `@handle`. `@here`: "Notify everyone in this channel who is online"; `@channel`: "Notify everyone in this channel"; `@everyone` (only in #general): "Notify everyone in the workspace" | Derived (copy recalled from Slack, not in F; `@channel` also answers "group") |
| Channel | `#` or lock glyph 16, name, context in 13 `content-sec` ("Not a member" style label for non-members, previous names matched) | Derived: CL BUcX channel entity; no topic shown |
| Emoji | glyph 20, `:name:` (aliases show their own name) | Derived |
| Command | row 60 tall, padding 0, icon tile 36 x 36 radius 4 fill #1d1c1d21 (selected #ffffff40), then `/name` bold with its usage hint, description below (13, `content-sec`, one line ellipsis), app name at the right; heading "Commands" style padding 16 16 8 | Measured: F `.c-texty_autocomplete--command`, `.p-slash_commands_autocomplete_menu__heading`; 60 tall is CL; the text arrangement is Derived |
| Headers | none by default (sections only under an experiment) | Measured: CL |
| Opens | `@` and `#` at once on the character (empty query lists everyone/everything cached); `:` after `:` plus 2 letters (a 1 letter token needs no list); `/` only at the start of the field. No debounce, local rows first | Measured: CL AUTOCOMPLETE-RULES; Derived for `@`/`#` empty-query row order |
| Results | at most 25 rows; people and emoji and groups and keywords first, then non-member channels, then archived. Within a group, score then name | Measured: CL AUTOCOMPLETE-RULES |
| Keys | Up and Down move and wrap, Tab and Enter insert the selected row (Enter does not send while the list is open), Esc closes, row 0 is selected on open, click inserts. Space: `@` and `#` stay open while a match is left, close when none; `:` closes on Space | Measured: CL (Tab, Enter, arrows, Esc); Space is Derived |
| Insert | `@name ` and `#name ` become mention and channel tokens followed by a space; `:name: ` for emoji; a command inserts `/name ` | Derived |

### Formatting toolbar and rich text in the field

| Item | Value | Status |
|---|---|---|
| Toolbar groups | B I U S ¶ (5), Link, Ordered, Bulleted (3), Quote, Code, Code block, Divider; separators after the paragraph menu and after Bulleted. Shortcuts: Bold ⌘B, Italic ⌘I, Underline ⌘U, Strike ⌘⇧X, Code ⌘⇧C, Link ⌘⇧U, Ordered ⌘⇧7, Bulleted ⌘⇧8, Quote ⌘⇧9, Code block ⌘⌥⇧C | Measured: CL COMPOSER-AUDIT; sizes in "Composer (channel)" |
| Active state | a button is active while the caret or selection has that format (fill `ctr-sec` darker, glyph `content-pry`); disabled in a heading for bold always | Derived (state rule Measured: CL `HeadingFormats`; colours Derived) |
| "Aa" toggle | hides or shows the formatting strip; the field grows or shrinks by the strip's 31 | Measured: CL; the height delta is from the strip row above |
| Bold, italic, underline, strike | applied as the weights of the message row; markdown typed (`*b*`, `_i_`, `~s~`, `` `c` ``) converts at the closing marker when the opening marker sits at a line start or after whitespace or punctuation | Measured: CL COMPOSER-AUDIT |
| Typed quote | `>` at a line start makes the line a quote at once and goes away | Measured: Slack desktop on Linux |
| Inline code | message row's code: monospace 12 (85% of the 15 body), colour #e01e5a light (ours #cc1b52, to read at 4.5:1) and #e8912d dark, fill #1d1c1d0a, 1 border #1d1c1d21, radius 3, padding 2 3 1 | Measured for dark colour: F `.sk-client-theme--dark .c-mrkdwn__code`; the rest Derived (the base rule is in the unreachable boot sheet) |
| Code block | field rule: fill #f8f8f8, 1 side and top borders #ddd, radius 4 on the first line, padding 0 8 (8 top on the first line), font 12 / 1.5, margin 4 above, 14 below, tab size 4 | Measured: F `.c-texty_input .ql-editor .ql-code-block` |
| Quote | padding-left 16, margin 4 0, a 4 wide bar at left 0 (radius 8) in `content-sec` dark, #ddd light; a list in a quote keeps the bar (padding-left 11) | Measured: F `blockquote`, `ql-border-*`; bar width and light colour Derived |
| Lists | padding-left 1.5em; marker box 24 wide, centred, `•` in the 15 Slack icon font for bullets, "1." counters for ordered; nested items add one indent step; Tab indents and Shift+Tab outdents, Enter on an empty item leaves the list | Measured: F `.c-texty_input .ql-editor ul>li:before`; indent step Derived |
| Links | link colour #1264a3 (the message link colour), underlined in the field only when the editor has the underlined-links variant; otherwise as the message row | Measured: F `.c-texty_input_unstyled__container--with_underlined_links .ql-editor a`; colour Derived |
| Link dialog (⌘⇧U) | modal width 520 (as the delete confirm), title "Add link" ("Edit link" on an existing link), fields "Text" and "Link", buttons Cancel and Save; with embeds in the selection the Text field is a half opacity preview and not editable | Measured: CL COMPOSER-AUDIT `ComposerLinkModal`; width Derived |

### Conversation details modal (channel)

| Item | Value | Status |
|---|---|---|
| Open | ⌘⇧I, the channel name in the header, or "Channel details" in the ⋮ menu; the menu's "Edit settings" opens it on Settings | Measured: CL CHANNELS-AUDIT |
| Surface | 580 wide, max height 765 (window less 2 x 68), radius 8, side inset 28; stacked edit dialogs 520 | Measured: CL `details.go` cdWidth, cdMaxH, cdMargin |
| Header | channel (not DM) 130 tall: title 22/30 weight 900 at y 20 with `#` or lock, close button 36 at the right, buttons at y 62 (star split 56, notifications button, Huddle or "Start a Call" menu, outline small 28 tall radius 4 border #5e5d60 at .45, 13 bold), tabs at y 98 | Measured: CL `details.go` |
| Tabs | About, Members (count), Agents & apps (count) or Integrations, Automations, Tabs, Settings (no Settings in a 1:1 DM) | Measured: CL `cdTabLabels` |
| Field rows | card with radius 12 and 1 border #1d1c1d21, card inset 28; row padding 16 20, label 15/22 bold, "Edit" 13/18 bold #1264a3 at the right, value 15/22 below; row about 77 tall | Measured: CL `cdField`, CHANNELS-AUDIT |
| About rows in order | "Channel name" (# and name, Edit), "Topic" (placeholder "Add a topic"), "Description" ("Add a description"), "Managed by" (name, blue info glyph), "Created by" ("<name> on May 17, 2026", no Edit), "Files" (skip), "Leave channel" (red, 55 tall), "Channel ID: <id>" 13/18 muted with a copy glyph | Measured: CL (order from `details.go`; Files row not drawn there) |
| Edit topic or description | stacked 520, title 22/30 weight 900, input max 250, hints "Let people know what **#name** is focused on right now (ex. a project milestone). Topics are always visible in the header." and "Let people know what this channel is for.", Cancel and Save 80 x 36, Enter saves | Measured: CL CHANNELS-AUDIT |
| Rename this channel | field "Channel name", placeholder "e.g. marketing", hint "Names must be lowercase, without spaces or periods, and can’t be longer than 80 characters."; input lowercases, drops leading `#`, spaces become `-`; checked 500 ms later; button "Save Changes" disabled until changed. Errors: "{name} is already taken by a channel, username, or user group.", "Channel names can’t support special characters (i.e. !#$%&).", "Oops, something went wrong with renaming the channel. Please try again." | Measured: CL `rename_channel.go` |
| Members tab | sticky search row padding 16 28, placeholder "Find people or agents" (older builds "Find members"), first row "Add people or agents" (36 tile, bold label, row 60), member rows 60 tall, avatar 36 gap 12, bold display name then real name, presence dot, "Channel Manager" pill (13/18, padding 4 8, radius 16, fill #1d1c1d0f); "…" 28 button on hover with "Remove from channel" (danger), "Make Channel Manager" | Measured: CL `details.go`, CHANNELS-AUDIT |
| Integrations | section "Apps" with "Bring the tools you need into this channel to pull reports, start calls, file tickets and more." and the "Add an App" button; app rows padding 12, icon 36 radius 8, bold name plus APP badge (10/12.5 bold, radius 2), tagline below | Measured: CL `details.go` |
| Settings | rows in order: Channel name (rename), permissions sections, Message history, then managing: "Change to a private channel", "Archive channel for everyone" in red. Huddles toggle exists only in Slack's own list and is skipped | Measured: CL CHANNELS-AUDIT; Huddles Derived |
| Leave | public channel: leaves at once. Private: "Leave <name>" / "When you leave a private channel, you’ll no longer be able to see any of its messages. To rejoin this channel later, you’ll need to be invited." Cancel and "Leave Channel" | Measured: CL CHANNELS-AUDIT |
| Archive | title "Archive this channel?"; "When you archive a channel, it’s archived for everyone. That means…"; bullets "No one will be able to send messages to the channel", "Any apps installed in the channel will be disabled", "If there are external people in this channel, they will be removed. They’ll still have access to the chat history."; "You’ll still be able to find the channel’s contents via search. And you can always unarchive the channel in the future, if you’d like."; button "Archive Channel" | Measured: CL `archive_channel.go`, H 213185307 for the path |
| DM variant | header 188 tall with a 72 avatar at (28, 28) and the name at x 116; About has the other person's "local time" line ("<time> local time", "View full profile"), "Add people to this conversation" row, Topic, no Settings tab | Measured: CL `details.go`; email row not drawn there (skip) |

### Notifications per channel (the bell)

The bell opens a menu, not a modal. A modal exists only behind its More options.

| Item | Value | Status |
|---|---|---|
| Menu | 300 wide, right aligned under the bell. "Notify you about…", then three radio rows with descriptions: "All new posts", "Just mentions" (description "@you" when @channel is off), "Mute and hide" ("Mute channel" on older builds; toggles muted). The checked row carries a "Customized" tag when its advanced settings differ | Measured: CL `notify_menu.go`, CHANNELS-AUDIT |
| More options | "Temporarily mute…" with "Until tomorrow" (ends at the day's notification end, 09:00 when unset) and "1 hour"; "Edit default preferences" (opens Preferences > Notifications); "Advanced settings" | Measured: CL `notify_menu.go` |
| Toast | "#x muted for 1 hour." or "#x muted until tomorrow." with Undo (ours puts the outcome first: "Muted for 1 hour: #x") | Measured: CL |
| Advanced settings modal | 600 wide, no footer, title "Advanced settings", subtitle "Notifications set to all new posts" / "just mentions" / "nothing" / "Notifications are muted"; switches "Desktop notifications" ("You’ll see a banner when new messages come in."), "Mobile notifications", "Badge every new message in your sidebar", "Follow every thread", "Get broadcast messages"; every switch writes at once. The mobile override radios are skipped | Measured: CL `channel_notify_modal.go` |

### Do Not Disturb

| Item | Value | Status |
|---|---|---|
| Entry | profile menu, hover "Notifications" (older "Pause notifications"), then a time frame or "Custom"; while paused the same item reads "Resume notifications" | Measured: H 214908388 |
| Rows | 30 minutes, 1 hour, 2 hours, Until tomorrow, Until next week, Custom, then "Set a notification schedule" (opens Preferences, Working hours) | Derived (H gives the shape only: "a time frame ... or Custom") |
| Badge | a snooze (zzz) glyph beside the name for everyone; on our avatar a small badge at the avatar's bottom right, 12 | Measured: H "snooze icon next to your name"; size Derived |
| Schedule editor | Preferences > Working hours (Availability): "Allow notifications" select Every day, Weekdays, Custom; two selects of half hour options plus Midnight; Weekdays adds "You won't receive notifications on Saturday or Sunday."; Custom rows 36 tall, 16 apart, 120 day label, "None" option (the "All day" option of a custom day is Derived, not seen in the sources) | Measured: CL PREFS-AUDIT, H |
| Slash | `/dnd for 15 mins`, `/dnd until 5pm`, `/dnd off` | Measured: H 214908388 |

### Preferences > Notifications pane

Order in Slack: Messaging defaults and About notifications, How to notify you (Desktop, Mobile boxes), What to notify you about (Everything, Mentions and direct messages), Also notify you about (Thread replies, VIPs, New huddles, mobile overrides), What to show in Activity, Channel keywords, Reminders, When you're not active on desktop, Sound & appearance (H, CL PREFS-AUDIT). We build: How to notify you (Desktop notifications box), What to notify you about (select "Everything" / "Mentions and direct messages"), Channel keywords (field, comma separated, max 100, matches case insensitively and highlighted yellow), Notification schedule link, on Windows a taskbar flash, Sounds ("Mute all sounds from Slack"; Slack's section is Sound & appearance). Skipped: mobile overrides, VIPs, huddle sounds, Activity feed, reminders, inactive-on-desktop timing, delivery options. Measured: H 201355156, CL. Sizes follow the Preferences modal above (Derived).

### Slash command reply (ephemeral)

| Item | Value | Status |
|---|---|---|
| Label | above the message: "Only visible to you" with an eye glyph, 13, `content-sec` (#1d1c1db3), margin-bottom -4 | Measured: F `.c-message_kit__labels__label`, CL MESSAGES-AUDIT |
| Row | a normal message row from the app or Slackbot, with the label over it; no reactions, hover toolbar limited; an inline "Dismiss message" link at the end | Derived (dismiss from memory) |

## Search menu (measured)

The panel that opens from the title bar search field while typing. Measured from one Retina screenshot of the official client (dark; the shot is kept out of git, it holds real names). Unlike the sections above, every value here is **pt at 100% zoom**, the unit `theme.rs` and `ui/search_menu.rs` use. Axes: x from the panel's left edge, y from the panel's top edge, unless named otherwise. Tolerance about 1 px of the shot, which is 0.8 pt.

Scale: the shot shows 1 pt = 1.2235 px. Three anchors the doc or the app already has agree on it: the rail's item pitch (68 pt at 100% = 54.4 x 1.25 above, 83.2 px in the shot, 1.2235), the sidebar row pitch (28.125 pt = 22.5 x 1.25, 34.4 px, 1.223) and our own title field next to it in the same shot (`TITLE_SEARCH_W` 370 pt, 453 px, 1.224). The rail's selected Home tile measures 43.5 x 44 px, which is 35.6 x 36 pt (the doc has 30 x 28 at 80% zoom, 37.5 x 35 at 100%). The prompt's "34.6 pt" tile is not in this doc and does not fit the pitches (it would give 1.27), so it was not used.

| Item | px in shot | pt | Notes |
|---|---|---|---|
| Panel width | 817 (x 1090 to 1907) | 668 | 1.8 x the title field (370). Centred on the window (panel centre x 1498.5, window centre about 1499), not on the field |
| Panel height | 902 with 12 results | content, 737 here | Field, rows, footer; capped by the window |
| Panel top | about 2 | 2 | Overlaps the title bar: the field is in the panel. Ours is 40 where the macOS window buttons are drawn over the content, or where the panel would reach under the window buttons on Windows and Linux (see "Our bar") |
| Corner radius | about 12 | 10 | Read from the bottom corners (the top ones sit under the window edge) |
| Field row | 65 (y 2 to 67) | 53 | Includes the 1 px divider under it |
| Field magnifier | 21 x 22 at x 27 | 18, 22 from the edge | Field text starts at x 70 px = 57 pt, same size as the rows (cap 14 px) |
| Field right side | "Clear" text, then a filter icon | | Clear is 13 pt muted. The filter icon is not built |
| Gap field divider to first row | 10.5 | 8.6 | |
| Row pitch | 49.0 | 40.0 | All rows, one line each, no gaps between them |
| Selected row | 49 tall, full panel width | 40, inset 0, radius 0 | Fill about 4% lighter than the panel (dark 34,38,41 on 28,29,33). "Enter" hint on the right: text ends 23 px = 19 pt from the panel edge, on a chip |
| Icon cell | avatar x 21 to 50, 29.3 square | 24 square at x 17 | Rounded about 4 pt. Icon centre at x 29 pt |
| Magnifier and lines glyph in a row | 20 | 16 | |
| `#` and lock | 29 tile, 4 pt radius, fill slightly lighter than the panel | 24 tile | Glyph about 16 |
| Group DM mark | 24 cell: avatar about 15, count tile about 16 at its bottom right | | Count is the number of people besides you |
| Presence dot | about 12 | 10, bottom right of the avatar | Ring where the panel colour shows |
| Text start | x 65 | 53 | 12 pt after the icon cell |
| Font | cap height 14 (names), 12 (muted) | 15 and 13 (cap 11.4 and 9.8 pt; Lato cap is 0.7165 em, so 15.9 and 13.7, so 15 to 16 and 13 to 14) | Regular weight; only matched letters bold. Names near white, real name, date and hints muted grey. Real name after a middle dot, 13 |
| Side padding | 21 (icon), 23 (right hint) | 17 inside the row (icon cell left edge) | |
| Section divider | 20 between rows (1 line) | 16.4: 8, line, 8 | One divider after the "Show results" rows; the people, channels and group DMs follow without another |
| Last row to footer line | 14.5 | 12 | |
| Footer | 56 (y 847 to 903) | 45 | 1 px line on top. Two key caps (up, down) 25 px = 20 pt square, 4 apart, radius 4, then "Select" 13 muted. "Give feedback" on the right, in the link colour (not built) |
| Rows in the shot | 2 "Show results", Ask Slackbot, divider, 12 conversations | | Order: people, channel, group DMs, private channels. Matched letters bold, also inside words |
| Row copy | "Show results for: x" (x bold), "Show results in this channel for: x" | | The first row is selected on open |

### Our bar (not Slack's)

The field at rest is the closed form of the panel, unlike Slack's translucent pill. Window coordinates, pt at 100% zoom, y from the window's top.

| Item | pt |
|---|---|
| Bar | 370 x 30 at y 5, centred; popup fill and ring, radius 10 |
| Bar in a narrow window | starts 8 after the history buttons (x 208 on macOS; 107 past the window buttons on the left on Windows and Linux), then shrinks; on Windows and Linux it ends 4 before the window buttons on the right |
| macOS window buttons, as this build links (SDK 15.5) | x 7 to 61, y 6 to 22 (measured from AppKit); x 9 to 69, y 9 to 23 with the macOS 26 SDK (Rune's figures) |
| Panel top | 40, under the title bar, and never above y 25 in window points (below the buttons, which the zoom does not move); 2 in macOS full screen. On Windows and Linux, where Rune draws the window buttons over the title bar, 2 while the panel clears them and 40 when it would reach under them |

Not built: Ask Slackbot (Slack AI is out of scope), Give feedback, the filter icon.
