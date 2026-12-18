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
| Icon glyph | 14 to 15 wide x 14 to 15 tall, line style, 1.5 stroke |
| Selected item (Home) | rounded tile 30 x 28 at x 13.5 to 43, y 143 to 170, radius about 8, fill in colour table |
| Label | centred, cap height 6.5, about 9 pt, regular. Label cap top is 15 below the icon bottom |
| Count badge (Activity) | 12 wide x 13 tall circle at x 34.5 to 46.5, y 247.5 to 260, top right of the icon, 8 pt bold digit |
| Unread dot (Home) | small dot at the tile's top right (size not measured) |
| Bottom group | "+" add-workspace button centred y 743, mode toggle centred y 785, user avatar 29 x 29 at x 13.5 to 42.5, y 812 to 841, presence dot at its bottom right |

Row y (top of each label cap): 121, 175.5, 230, 284.5, 338.5, 393. The two-line label "Agents & tools" runs 447.5 to 463.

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
| Row text | 12 pt (cap height 8.5, x-height 6 to 6.5), regular. Unread rows bold, brighter colour |
| First-level icon (top items, section icons) | glyph x 70.5 to 80.5 (10.5 wide, approx), text starts x 89 |
| Channel row | "#" or lock glyph x 83.5 to 93 (9.5 wide), text starts x 101.5 |
| Direct message row | avatar about 13 x 13 at x 82 to 95 with a small presence dot (about 4) at its bottom right, text x 101.5. Group DM shows a 13 x 13 tile with the member count |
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
| Name | bold, cap height 9 (about 12.8 pt), same size as body. Baseline 36 px (18 pt) above the first body line baseline |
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
| Scrollbar | overlay thumb 6 wide at x 721.5 to 727.5 |

Single-line header message total (avatar top to next avatar top) = 19.5 + 23 = 42.5.

### Day separator

The shots show only the sticky day pill, not an in-list separator row. The in-list row height is not measurable. Sticky pill: 80 x 24.5 (x 463 to 543, y 106 to 130.5), centred in the pane, fully rounded, fill = pane background, 0.5 to 1 border, bold 12 pt label plus a small chevron. T6 uses the same pill centred on a hairline rule for the in-list separator and a row height of 40 (derived, unmeasured).

### Composer (channel)

| Item | Value |
|---|---|
| Box | x 291 to 715.5 (425 wide), y 743 to 837 (94 tall), radius about 6, 0.5 border |
| Margins | 16 from the pane's left edge, 16 right, 19.5 above the card bottom |
| Formatting strip (top row) | 31 tall (y 743.5 to 774.5), icons about 12, pitch 25 (bold, italic, underline, strike, paragraph, link, ordered list, bullet list, quote, code, code block, block). Separators 1 wide between groups |
| Input area | placeholder 12.8 pt at baseline y 789.5, secondary colour |
| Bottom row | centre y 820. "+" button, "Aa", emoji, mention, then video, mic, then slash, send at the far right (disabled grey) with a chevron |

### Thread (shot: opened full width in the main pane)

| Item | Value |
|---|---|
| Header | back chevron x 296 to 302.5, "Thread" bold at x 320, the channel label in secondary colour after it, overflow icon at the right (x 709 to 711). Header centre y 51.5, same height as the channel header title row. No tab row, no divider under it |
| Root message | avatar 29 x 29 at x 288, top y 87.5. Name bold, then the age ("12 minutes ago" style) in secondary colour, then body at line height 18 (first body line top y 109, next 127.5) |
| Composer | x 288 to 718.5 (430.5 wide), y 151.5 to 264.5 (113 tall), 15.5 below the last body line. Strip with formatting icons, placeholder "Reply to thread...", a checkbox row "Also send as direct message" (11 pt secondary), then the bottom icon row and send |
| Replies | none in the shot, so reply row heights are unmeasured. Use the channel message rules (header, continuation) |
| Side panel | the shots do not show the side panel. In the normal layout the thread opens in a resizable panel on the right of the channel (sourced below). Phase 0 builds neither |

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
| `border_strong` (composer) | #5e5d6073 | #797c81 | Sourced: A `otl-sec`, B `otl-pry` |
| `divider` | #5e5d6021 | #797c814d | Sourced: A/B `otl-ter` (alpha over the pane) |
| `hover` (message) | #f8f8f8 | #f8f8f80f over pane = #272a2e | Dark sourced (B `surf-pry`, matches the shot). Light derived: the token `surf-pry` gives #f2f2f2 but Slack's light hover reads lighter, so #f8f8f8 (`base-sec`) is the guess |
| `hover_pressed` | #4544470f / #45444721 | #f8f8f814 / #f8f8f82e | Sourced: A/B `base-pry-hover`, `base-pry-pressed` (for buttons) |
| `hover_sidebar` (sidebar row hover overlay) | #39063a21 | #efe1f514 | Sourced for the palette, derived for the use: A/B `plt-aubergine-hover` (`aubergine-100` at 13% in light, at 8% in dark). Slack's own sidebar hover token is not published |
| `hover_pane` (button hover overlay in the pane) | #4544470f | #f8f8f814 | Sourced: A/B `base-pry-hover` |
| `hover_accent` (primary button hover overlay) | #122a5921 | #d8eef614 | Sourced: A/B `base-inv-hgl-1-hover` (the accent blue is `base-inv-hgl-1`) |
| `hover_rail` (rail item hover overlay) | #ffffff26 | #ffffff26 | Derived: white at 15%, between nothing and the 25% selected tile. Not published |
| Link hover | underline in the link colour | same | Slack's links have no underline at rest and underline on hover. Not measured on a current client |
| `link` | #1264a3 | #2ba5ce | Sourced: A/B `content-hgl-1` |
| `accent_blue` (focus ring, primary button) | #1264a3 | #0a77a7 | Sourced: A/B `base-inv-hgl-1` |
| `presence_active` | #007a5a | #177e56 | Sourced: A/B `base-inv-hgl-2`. The 2019 default theme string uses #2bac76 (C) |
| `danger` (error, unread mention red) | #e01e5a | #d3305d | Sourced: A/B `base-inv-imp` |
| `highlight_yellow` (mention highlight in message) | #fffae0 | #2f1e00 | Sourced: A/B `base-hgl-3` (the dark value is also the channel-icon tile fill in the shot) |
| `new_messages_marker` | #cd2553 | #de4e2a | Light: C mention badge colour of the default theme string, derived as the marker. Dark: D `newMessageSeparator`. Neither confirmed on a current client |
| `frame` (rail, title bar) | #611f69 | #431349 | Derived: A `aubergine-80` (light) and B dark `aubergine-10`. The shots' frame top (#5f1f66, #421347) matches within 1 per channel. Solid, no gradient (the gradient is a theme preference, E) |
| `sidebar_bg` | #efe9f0 | #211325 | Derived. Light: white 90% over `frame` (shots: #efe9ef). Dark: measured on the shots at the frame top, since the darkening overlay is not published |
| `sidebar_text` | #5e345e | #bda9c3 | Measured on the shots. Not published. Light is about `aubergine-100` (#39063a) at 80%; dark is about B `aubergine-80` (#d8bae1) dimmed |
| `sidebar_text_unread` | #39063a | #f8f8f8 | Light sourced: A `aubergine-100`. Dark: B `content-pry` |
| `sidebar_selected_bg` | #1164a3 | #1164a3 | Unsourced for the current client. Derived from the long-standing Aubergine "Active Item" value (C, #1164A3). The shots' green is the user's theme |
| `sidebar_selected_text` | #ffffff | #ffffff | Same source as above (C "Active Item Text") |
| `rail_selected_tile` | #ffffff at 25% over `frame` | #ffffff at 25% over `frame` | Derived: the shots' tile (#835389 over #5f1f66-ish, #6b4770 over #421347) is about 20 to 25% white over the frame. Not published |
| `badge_bg` (rail count, Unread mentions pill) | #83388a | #cfa1de | Derived. Both equal the Slack ramp exactly (A `aubergine-70`; B dark `aubergine-70`), so they come from the Aubergine palette and not a custom pick. The default may be Slack red instead (`danger`) |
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
