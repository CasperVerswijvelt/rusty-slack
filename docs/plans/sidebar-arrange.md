# sidebar-arrange (piece 16)

User goal: put conversations, sections, rail tabs and workspaces where I want them, as in Slack.

Sources (Slack help 360043207674, 212596808, 1500002200741): "drag and drop any conversation to a section"; default sections
"click and drag to reorder"; section menu has Sort (alphabetically, by Recency, by Priority), Filter, Rename (name and emoji);
"Manage my sidebar" has "Filter and sort" and "Bulk manage conversations" (check conversations, "Move to…");
Preferences > Navigation: "Configure these tabs in the navigation bar", check boxes, "drag and drop the items to reorder them or
hover over an item and use the arrows", unchecked ones "appear under More"; workspaces: "click and drag the workspace icons".

## Already on main (reuse)
Section create, rename, delete, single move, star, per section filter, hide muted, folds, holds, optimistic writes with revert and
toast (`sync/sections.rs`), multi channel `move_channels`. Create and set are documented with `emoji`, so an emoji write is allowed.

## Rulings and defaults
- D1 The section's sort decides a row's place (Slack). A drop only chooses a section; the marker is on the whole section, never a
  line between rows. A drop on its own section does nothing. A drop on the built-in home section (channel on Channels, DM on Direct
  messages, app on Apps) takes it out of its custom section and Starred. A channel cannot drop on Direct messages, and so on. `Other` takes nothing.
- D2 No reorder call is known: section order is local per workspace. Until the first reorder Slack's order rules. After it the local
  order wins, a section new from Slack lands after its predecessor in Slack's list, a section that goes away keeps its remembered
  place, a deleted one is forgotten. Not said in the UI beyond the README (Slack's other clients simply keep theirs).
- D3 All sections can move, Starred and built-ins too. The top items (Unreads, Threads...) are not sections.
- D4 Order and per section sort live in a new store table that survives a schema reset (`KEPT`), key and value rows per workspace database.
- D5 Per section sort: "Same as sidebar" (start), Alphabetical, Recent activity. Direct messages under "Same as sidebar" stay recent.
  Local, not written to Slack. Priority left out: Slack does not say what it means. The header menu's Sort becomes the
  section's; the sidebar's own sort moves to "Manage my sidebar" (it also stays in Preferences > Sidebar), as Slack.
- D6 Rail tabs and workspace order live in `settings.json`, for all workspaces on this computer. Home cannot be hidden, but moved.
  Hidden tabs are listed on top of the More menu, More stays last and is selected while a hidden tab is open. Ctrl+1..5 stay tied to
  their tab; Ctrl+PageUp/Down step the shown ones. Cmd+1..9 and Ctrl+Tab follow the shown workspace order. A new workspace goes last.
- D7 Keyboard way: menu items. Row: Move to (exists). Header: Move section up, Move section down (disabled at the ends).
  Navigation pane: up and down buttons per row. Workspace menu: Move workspace up, down (only with two or more).
- D8 Bulk: "Bulk manage conversations" in the Manage menu, a dialog with find field, check boxes and "Move to…".
- Decide small details yourself, closest to Slack; list lasting ones for docs/review-later.md.

## Tasks
Rules for all: logic in slack-core with tests, Rune only in crates/app, files under 800 lines, motion tokens only in motion.rs.

### T0 arrange.rs (Sonnet)
`crates/core/src/arrange.rs`, exported from lib.rs. Generic over `T: Clone + PartialEq`.
- `enum Side { Before, After }`, `enum Newcomer { AfterNeighbour, Last }`
- `remembered(base: &[T], local: &[T], new: Newcomer) -> Vec<T>`: local order (duplicates dropped, ones not in base kept), each base
  item missing from local put after its nearest preceding base neighbour (none: first), or last. Empty local gives base.
- `merged(..same..) -> Vec<T>`: the above, only members of base.
- `moved(order: &[T], item: &T, anchor: &T, side: Side) -> Vec<T>`: item absent from order, absent anchor or item == anchor: unchanged.
- `stepped(shown: &[T], item: &T, up: bool) -> Option<(T, Side)>`: anchor for a one step move among shown ones, None at the end.
Tests: local kept, newcomer in the middle, first and last, several newcomers in a row keep base order, vanished kept by remembered and dropped by merged, move both sides, no-op moves.

### T1 Sections in core (Model: opus)
Files: core `view_sidebar.rs`, `view.rs`, `sync/{command,serve,sections}.rs` (split `sections.rs`, it is at 794), new
`sync/section_layout.rs`, `demo/sections.rs`, store `schema.rs` and `sections.rs`; tests in new files.
- Store: kept table `sidebar_local(name, value)`; get and set. No loss of the other KEPT tables, nor of existing caches when avoidable.
- `SidebarLayout` gets `order: Vec<String>` and `section_sort: BTreeMap<String, Sort>`. Order key: built-in kinds use a fixed name
  (starred, channels, direct_messages, apps) whatever Slack's id is, others the id. `sidebar()` merges with Slack's list. Per section
  filter keys stay as they are.
- `SidebarSection` gets `emoji: Option<String>` (bare name, "" is None), `sort: Option<Sort>` (own choice), `effective_sort`, `can_move_up`, `can_move_down` (among shown sections).
- Commands: `MoveSection { section, anchor, side }` (ids as shown), `SetSectionSort { section, sort: Option<Sort> }`,
  `CreateSection` and `RenameSection` gain `emoji: String`; `MoveToSection` takes `channels: Vec<String>` (one write; revert puts all back).
  Starring several: one `stars.add` each, a failed one goes back alone, one toast.
- `drop_on(row: &ChannelRow, from: &SidebarSection, to: &SidebarSection) -> Option<SectionDrop>` (`Star`, `Into(id)`, `Home`), by D1; the row menu's "Move to" uses the same rule where it overlaps. A `pending:` section takes no drop, but can be moved: its key follows the real id.
- A failed create drops the key, a failed delete puts order and sort back. The model never applies an older list over the local order.
Tests: order survives a sync, a restart, a schema reset, fallback mode and a section event; new section's place; hidden empty section keeps its place; pending id swap; delete forgets, failed delete restores; section sort against the sidebar's, DMs; emoji in create and rename, realtime emoji; drop rules table; multi move with failure reverts all; starring several with one failure.

### T2 Rail tabs and workspace order, without drag (Sonnet)
Files: core `rail_tab.rs`, `settings.rs`, new `nav_prefs.rs`; app `rail.rs` (split the More menu out if it grows), `workspaces.rs`, `keys.rs`, `prefs.rs`, new `prefs/navigation.rs`.
- `Settings.rail_order: Vec<RailTab>`, `rail_hidden: Vec<RailTab>`, `workspace_order: Vec<String>`; lenient load (unknown names skipped, Home never hidden).
- core `shown_tabs(&Settings) -> Vec<RailTab>`, `hidden_tabs`, `set_tab_shown`, `move_tab(tab, anchor, side)`, `ordered_workspaces(teams, &Settings)`, `move_workspace`.
- Navigation pane after Notifications: title "Navigation", text "Configure these tabs in the navigation bar", a row per tab: check box, icon, name, up and down buttons. Applies live. Home's box is checked and disabled.
- Workspace menu items per D7. Order kept when a signed out workspace comes back.
States: hiding the open tab keeps its view, More is selected. Rail changes: tiles ease as motion.md allows (fade in and out, others glide).
Tests: core rules and load; app: hide a tab, More lists and opens it, Ctrl+PageDown skips it, Cmd+1 follows the order.

### T3 Section menus and dialog (Sonnet, after T1)
Files: app `section_menus.rs`, `form_modal.rs`, `emoji_picker.rs`, header glyph in `sidebar.rs`.
- Header menu: Move section up, Move section down, Sort (Same as sidebar, Alphabetical, Recent activity). Manage menu: Sort.
- Create and Rename dialog: emoji button before the name (smiley when none), opens the picker, can be removed. The header draws the emoji in the icon's place; workspace custom emoji too; caret on hover as now. "Move to" menus show it where rows have icons.
- Row and header menus open from the keyboard (Shift+F10 or the menu key, if Rune gives it, on the focused element); check first, main may have it.
Tests: menu sends the right command, disabled ends, dialog sends emoji, rename keeps an emoji not touched.

### T4 Drag in the sidebar (Model: opus, after T1)
Files: new app `ui/arrange_drag.rs`, `sidebar.rs`, `sidebar_hold.rs`, `motion.rs` if a token use is missing.
- Rune payload drag (`on_drag_payload`, `drag_preview`, `on_payload_hover`, `on_payload_drop`, `on_payload_drag_end`); check Rune's own edge scroll (`rune-runtime/src/runtime/scroll/drag_edge.rs`, `AutoScrollConfig` in the kit) before writing one.
- Row: preview is the row on the sidebar surface under the pointer, the source dims; the section under the pointer that takes it (`drop_on`) is marked: fill of the header and an outline of the section in existing theme colours. A collapsed section takes a drop too (it does not open).
- Header: preview is the header; a line (existing accent colour, 2 pt) between sections shows the place, above or below the middle of the hovered section, none where the drop changes nothing. Folded state unchanged.
- Escape, release outside, window blur and a view change of workspace cancel. A click still opens or folds; right click still opens the menu. Below Rune's threshold nothing starts. The hold keeps rows while dragging.
- Drop: the moved row folds out and in (existing row folds), a moved section glides with its rows over MEDIUM on CURVE; instant with Reduce Motion. No row under the pointer jumps during the drag; edge scroll near top and bottom, also with a still pointer.
- The reorder part (payload, marker line, before or after by the middle) is reusable for T5.
Tests in `tests/arrange_drag.rs`: row to custom, to Starred, to home, refused target, own section no-op, header reorder both ways, Escape, click still works, edge scroll, a failed write puts the row back with a toast, motion of a moved section and Reduce Motion.

### T5 Drag in the rail and the Navigation pane (Sonnet, after T2 and T4)
Workspace tiles and tab rows drag with T4's helper; marker line; Escape. The add tile, More and rail items themselves do not drag. Also the edge scroll of a rail too short. Tests: workspace reorder and Cmd+1, tab reorder in the pane, Escape.

### T6 Bulk manage conversations (Sonnet, after T3)
Dialog from the Manage menu: find field, the sidebar's conversations with check boxes and their section's name, count, "Move to…" (Starred, custom, home as "Remove from section", New section…). Filter and selection rules in core. Closes after the move. Tests: core filter keeps checked ones, the move sends one command; app: check two, move.

### T7 Close
Scenes for: emoji sections, drag marker (row and header), Navigation pane, More with hidden tabs, bulk dialog, light and dark. README, decisions.md (supersedes line 77 on sort), review-later.md (D4, D6 and lasting defaults), live-testing.md (record `move` with several channels, emoji on create and set, and what the web client sends on a section reorder), motion.md. Delete this file. Land.

## Preflight (wins over the tasks above it)
All core (T1):
- P1 `section_sort` uses the fixed name key like the order; `section_show` stays by id. Both store under one key function.
- P2 Place channels in Slack's section order first (a channel in two sections keeps its slot), then sort the sections for display by rank. Never rebuild the list from keys: two sections with one key both survive. The merge base is every section, hidden, empty and synthetic ones too.
- P3 Once a local order exists, a newcomer's place is saved the first time it is seen, so it does not follow a neighbour later.
- P4 Delete: the key is forgotten only on success or the deleted event, so nothing needs restoring. Pending: replace the key by the real id, never both, also when the event came first; prune `pending:` keys at load.
- P5 Multi move: revert per channel and only where it still sits in the failed target. Moves out of Starred hold the star reread guard (`rereads.stars.write()`).
- P6 Commands take lists: `MoveToSection{channels, section}`, `MoveHome{channels}`, `SetStarred{channels, starred}`, `CreateSection{name, emoji, channels}`. Home is resolved in core per conversation, also when the built-in section is synthetic (not in Slack's list). The row carries its home kind from core. If core cannot tell an app's DM from a DM, home follows what main shows (Direct messages).
- P7 Rename must not return early when only the emoji changed, and its revert restores both. slack-api `create_section`, `source.rs`, `client.rs`, `session.rs` and the demo take the emoji.
- P8 A new KEPT table is created on every open: no `VERSION` bump.
- P9 Row drops need `sections_editable`; section order and sort are local and always work.
- P10 Tests also: a doubly listed channel after a reorder, two sections with one key, overlapping second move, key navigation and Collapse all follow the drawn order.
Drag (T4):
- P11 No empty built-in section is inserted during a drag. Row menu gets "Remove from section" (home) where it applies.
- P12 `sidebar_hold.rs` compares ids over all sections: compare (section, id), so one moved row folds out and in, for every single move by the user (drop, menu, star). Several rows at once land at once. Holds last through the drag and are released at its end. The wake-up commit (`intake.rs`) animates for a section move too.
- P13 Rune: payload drag. Edge scroll, hover with a still pointer after a scroll, Escape, blur and no click after a drag are built in: write none of them. `RowDrag{team,..}`, `SectionDrag{team,..}`; the section wrapper is the one target (`accepts_payload`, `on_payload_hover`, `on_payload_drop_as`); clear the marker in `on_payload_drag_end`; marker is an absolute overlay; workspace switch calls `tx.cancel_pointer()` where it can, a team mismatch is refused.
- P14 Glide: first test `El::frame_motion(Motion::size(MEDIUM))` on a keyed wrapper outside the fold, on only while a section glides, `raise()` the moved one, `tx.animated()` for that commit. If it does not glide a reordered child, use `.growth(GrowthSpec::default())` on the sections column (Rune `row_reorder_tests.rs`) and check folds do not animate twice. `fold_mounts` calls `tx.instant()`, which wins: a row fold and a section glide never share a commit. The menu moves glide the same way.
Rail (T2, T5):
- P15 Navigation goes after Notifications. The pane steps among all rows; the rail lists shown ones. Ctrl+PageUp/Down from a hidden open tab goes to the nearest shown one by the full order.
- P16 With Activity hidden its badge shows on More and on its menu item.
- P17 Workspace order never rewrites `sessions.json` (`slack-live` picks by place). Reorder and remap every index (`active`, `rail_target`, `remove_workspace`, tile captures) by team id in one function. Never store an empty team id; a signed out team keeps its place. Tests: sign out and add after a reorder.
- P18 Settings: tab lists parsed per entry, duplicates dropped, missing tabs added, Home never hidden.
Menus (T3):
- P19 Two sorts, two labels: Manage menu "Sort" is the sidebar's (written to Slack as now), a section's Sort starts with "Same as sidebar".
- P20 An unknown emoji name draws the folder icon.
- P21 Files near 800: `sync/sections.rs`, `state.rs`, `command.rs`, `intake.rs`: split by subject when touched.

## Progress
- [x] T0 [x] T1 [x] T2 [ ] T3 [ ] T4 [ ] T5 [ ] T6 [ ] T7
