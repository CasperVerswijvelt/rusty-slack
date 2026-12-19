//! The emoji picker popover (slack-ui.md "Emoji picker popover"): a search field, a tab row, a
//! grid of sections from `slack_core::emoji_groups` (search results replace them) and a footer
//! with the hovered emoji's `:name:`. A tab scrolls its section to the top. It shows at once and fades out over `Motion::SHORT`.
//! Opened from a message (the toolbar's Add reaction or the add pill) it adds your reaction;
//! opened from a composer it inserts `:name:` at the caret.

use super::{
    Pane, State, clickable::clickable, icons, pane_info, reactions, switcher::appear_now, theme::*,
};
use rune::{
    El, GrowthSpec, ScrollPos, ScrollSpec, Spring, SurfaceFit, TextEdit, TextStyle, Tx, col,
    edit_access_opt, el, icon, row, text, text_input,
};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{EmojiGroup, EmojiRef, emoji_groups, search_emoji};
use std::borrow::Cow;
use std::rc::Rc;

/// Key of the search field: focused on open.
pub(super) const SEARCH_KEY: &str = "emoji-search";

/// What the picked emoji goes to.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Target {
    /// A reaction on message `ts` of `pane`'s list.
    Message { pane: Pane, ts: String },
    /// The caret of `pane`'s composer.
    Composer(Pane),
}

/// The open picker.
pub(super) struct Picker {
    pub target: Target,
    /// Key of the element it hangs from.
    pub anchor: String,
    pub search: TextEdit,
    /// The emoji under the pointer, for the footer.
    pub hovered: Option<EmojiRef>,
    /// The sections, fixed at open (the grid builds from them on every hover).
    groups: Rc<Vec<EmojiGroup>>,
    /// The grid's rows: headers and cell rows, all `PICKER_ROW_H` tall.
    rows: Rc<Vec<GridRow>>,
    /// The section at the top of the grid, for the active tab.
    top: usize,
    /// The tab last clicked and the offset it scrolled to: the scroll events of that jump keep it
    /// active, even when the end of the grid clamps the offset. Any other scroll clears it.
    pin: Option<Pin>,
}

/// A tab jump: the clicked tab and the offset it asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pin {
    tab: usize,
    target: f32,
}

/// One row of the sectioned grid.
#[derive(Clone, Copy)]
enum GridRow {
    Header(usize),
    /// The cells `start..start + PICKER_COLUMNS` of a group.
    Cells(usize, usize),
}

impl GridRow {
    fn key(self) -> String {
        match self {
            GridRow::Header(g) => section_key(g),
            GridRow::Cells(g, at) => format!("emoji-row-{g}-{}", at / PICKER_COLUMNS),
        }
    }
}

fn grid_rows(groups: &[EmojiGroup]) -> Vec<GridRow> {
    let mut rows = Vec::new();
    for (g, group) in groups.iter().enumerate() {
        rows.push(GridRow::Header(g));
        rows.extend(
            (0..group.emoji.len())
                .step_by(PICKER_COLUMNS)
                .map(|at| GridRow::Cells(g, at)),
        );
    }
    rows
}

/// The query without the colons around a shortcode: ":" alone is no search.
fn query(text: &str) -> &str {
    text.trim().trim_matches(':').trim()
}

impl Picker {
    /// Applies a scroll of the grid; true when something drawn changed (active tab, footer).
    fn scrolled(&mut self, pos: &ScrollPos) -> bool {
        let y = pos.offset[1];
        let (top, pin) = active_after_scroll(&self.rows, self.pin, y, pos.max[1]);
        self.pin = pin;
        let mut changed = top != self.top;
        self.top = top;
        let gone = self.hovered.as_ref().is_some_and(|h| {
            row_of(&self.groups, &self.rows, &h.name)
                .is_some_and(|r| !row_in_view(r, y, pos.viewport[1]))
        });
        if gone {
            self.hovered = None;
            changed = true;
        }
        changed
    }

    /// The message the picker is for, in `pane`.
    pub fn is_for(&self, pane: Pane, ts: &str) -> bool {
        matches!(&self.target, Target::Message { pane: p, ts: t } if *p == pane && t == ts)
    }

    /// The message the picker is for, with its pane.
    pub fn message(&self) -> Option<(Pane, &str)> {
        match &self.target {
            Target::Message { pane, ts } => Some((*pane, ts)),
            Target::Composer(_) => None,
        }
    }

    /// The list the picker belongs to.
    pub fn pane(&self) -> Pane {
        match self.target {
            Target::Message { pane, .. } | Target::Composer(pane) => pane,
        }
    }
}

impl State {
    /// Opens the picker with an empty, focused search field.
    pub(super) fn open_picker(&mut self, target: Target, anchor: String, tx: &mut Tx) {
        self.menu = None;
        let groups = emoji_groups(&self.view.custom_emoji);
        self.picker = Some(Picker {
            target,
            anchor,
            search: TextEdit::default(),
            hovered: None,
            rows: Rc::new(grid_rows(&groups)),
            groups: Rc::new(groups),
            top: 0,
            pin: None,
        });
        tx.focus(SEARCH_KEY, true);
    }

    /// Closes the picker; the focus goes back to the composer it belongs to.
    pub(super) fn close_picker(&mut self) {
        if let Some(p) = self.picker.take() {
            self.focus_composer(p.pane());
        }
    }

    /// Picks emoji `name`: a reaction toggle on a message, or `:name:` in a composer.
    fn pick_emoji(&mut self, name: &str) {
        let Some(p) = self.picker.take() else { return };
        let pane = p.pane();
        match p.target {
            Target::Message { ts, .. } => self.toggle_reaction(&ts, name),
            Target::Composer(_) => {
                if let Some(id) = pane_info(&self.view, pane).map(|p| p.id) {
                    self.composer_mut(&id).insert(&format!(":{name}:"));
                    self.draft_edited(&id);
                }
            }
        }
        self.focus_composer(pane);
    }

    /// The pointer entered or left emoji `name`'s cell.
    fn hover_emoji(&mut self, e: &EmojiRef, on: bool) {
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        if on {
            p.hovered = Some(e.clone());
        } else if p.hovered.as_ref().is_some_and(|h| h.name == e.name) {
            p.hovered = None;
        }
    }

    /// Enter in the search field: the first match.
    fn pick_first(&mut self) {
        let q = self
            .picker
            .as_ref()
            .map(|p| query(&p.search.text).to_string());
        let first = q.filter(|q| !q.is_empty());
        let custom = self.view.custom_emoji.clone();
        if let Some(first) = first.and_then(|q| search_emoji(&q, 1, &custom).into_iter().next()) {
            self.pick_emoji(&first.name);
        }
    }
}

/// The picker and nothing else, while one is open.
pub(super) fn popover(s: &State, t: &Theme) -> Option<El> {
    let p = s.picker.as_ref()?;
    let field = text_input(&p.search, TextStyle::new(PICKER_SEARCH_FONT, 400.0))
        .key(SEARCH_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Search emoji", t.text_tertiary)
        .no_focus_ring()
        .label("Search emoji")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.picker.as_mut().map(|p| &mut p.search)
        }))
        .on_submit(|s: &mut State, _: &mut Tx| s.pick_first());
    let search = row()
        .w_full()
        .h(PICKER_SEARCH_H)
        .px(PICKER_SEARCH_PAD_X)
        .gap(PICKER_SEARCH_PAD_X / 2.0)
        .radius(PICKER_SEARCH_RADIUS)
        .border(z(0.8), t.composer_border)
        .focus_within_ring(z(0.8), 0.0, t.accent_blue)
        .center_y()
        .child(icon(&icons::SEARCH, PICKER_SEARCH_ICON).color(t.text_tertiary))
        .child(field);
    let searching = !query(&p.search.text).is_empty();
    let tabs = tab_row(p, searching, t);
    let t = *t;
    let cell = move |s: &State, e: &EmojiRef| {
        let name = e.name.clone();
        let hovered = e.clone();
        clickable(
            row()
                .key(format!("emoji-{}", e.name))
                .role("button")
                .label(e.name.clone())
                .size(PICKER_CELL_W, PICKER_CELL_H)
                .radius(PICKER_CELL_RADIUS)
                .center()
                .child(glyph(s, e, PICKER_EMOJI, "pick", &t)),
            t.hover_pane,
            Some(move |s: &mut State| s.pick_emoji(&name)),
        )
        .on_hover_change(move |s: &mut State, on: bool, _: &mut Tx| s.hover_emoji(&hovered, on))
    };
    let grid = if searching {
        let found = search_emoji(query(&p.search.text), PICKER_LIMIT, &s.view.custom_emoji);
        if found.is_empty() {
            col().w_full().grow(1.0).center().child(
                text("No emoji found")
                    .font(TextStyle::new(PICKER_SEARCH_FONT, 400.0))
                    .color(t.text_tertiary),
            )
        } else {
            scroller().child(col().children(found.chunks(PICKER_COLUMNS).enumerate().map(
                |(i, chunk)| {
                    row()
                        .key(format!("emoji-row-found-{i}"))
                        .pb(PICKER_CELL_GAP)
                        .gap(PICKER_CELL_GAP)
                        .children(chunk.iter().map(|e| cell(s, e)))
                },
            )))
        }
    } else {
        // Only the rows near the viewport are built: ~1,900 cells otherwise.
        let (groups, rows) = (p.groups.clone(), p.rows.clone());
        let keys = rows.clone();
        let growth = GrowthSpec {
            spring: Spring::NONE,
            ..GrowthSpec::default()
        };
        scroller()
            .on_scroll_offset_state(|s: &mut State, pos: ScrollPos, tx: &mut Tx| {
                if s.picker.as_mut().is_some_and(|p| p.scrolled(&pos)) {
                    return;
                }
                tx.live_only();
            })
            .child(
                col()
                    .key("emoji-rows")
                    .w_full()
                    .growth(growth)
                    .virtual_rows(
                        rows.len(),
                        PICKER_ROW_H,
                        move |_: &State, i| Cow::Owned(keys[i].key()),
                        move |s: &State, i| match rows[i] {
                            GridRow::Header(g) => row().w_full().h(PICKER_ROW_H).center_y().child(
                                text(groups[g].name)
                                    .font(TextStyle::new(PICKER_HEADER_FONT, 700.0))
                                    .color(t.text_secondary),
                            ),
                            GridRow::Cells(g, at) => {
                                let end = (at + PICKER_COLUMNS).min(groups[g].emoji.len());
                                row()
                                    .pb(PICKER_CELL_GAP)
                                    .gap(PICKER_CELL_GAP)
                                    .children(groups[g].emoji[at..end].iter().map(|e| cell(s, e)))
                            }
                        },
                    ),
            )
    };
    let footer = footer(s, p, &t);
    let surface = col()
        .key("emoji-picker")
        .role("dialog")
        .label("Emoji picker")
        .w(PICKER_W)
        .h(PICKER_H + PICKER_FOOTER_H)
        .radius(PICKER_RADIUS)
        .fill(t.pane_bg_raised)
        .border(z(0.8), t.popup_ring)
        .child(
            col()
                .w_full()
                .px(PICKER_PAD_X)
                .pt(PICKER_PAD_TOP)
                .pb(PICKER_PAD_BOTTOM)
                .child(search),
        )
        .child(tabs)
        .child(grid)
        .child(footer)
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.close_picker());
    let placed = FloatingPlacement::new(Placement::BottomStart)
        .gap(z(4.0))
        .apply(surface, &p.anchor);
    Some(appear_now(placed))
}

/// Key of the scrolling grid.
const GRID_KEY: &str = "emoji-grid";

/// The scrolling grid frame.
fn scroller() -> El {
    col()
        .key(GRID_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pl(PICKER_GRID_PAD_L)
        .scroll(ScrollSpec::default())
}

fn section_key(i: usize) -> String {
    format!("emoji-section-{i}")
}

/// Where section `at` starts in the grid's content (rows are uniform).
fn section_offset(rows: &[GridRow], at: usize) -> f32 {
    let row = rows
        .iter()
        .position(|r| matches!(r, GridRow::Header(g) if *g == at))
        .unwrap_or(0);
    row as f32 * PICKER_ROW_H
}

/// The section whose header is the last one at or above scroll offset `y`.
fn section_at(rows: &[GridRow], y: f32) -> usize {
    let row = ((y + 0.5) / PICKER_ROW_H) as usize;
    rows[..(row + 1).min(rows.len())]
        .iter()
        .rev()
        .find_map(|r| match r {
            GridRow::Header(g) => Some(*g),
            GridRow::Cells(..) => None,
        })
        .unwrap_or(0)
}

/// The active tab and pin after a scroll to offset `y` (`max` the largest offset): the pinned tab
/// while the scroll is the jump itself (its target, clamped at `max`), else the section at `y`.
fn active_after_scroll(
    rows: &[GridRow],
    pin: Option<Pin>,
    y: f32,
    max: f32,
) -> (usize, Option<Pin>) {
    match pin {
        Some(p) if (y - p.target.min(max)).abs() < 1.0 => (p.tab, Some(p)),
        _ => (section_at(rows, y), None),
    }
}

/// The grid row holding emoji `name`.
fn row_of(groups: &[EmojiGroup], rows: &[GridRow], name: &str) -> Option<usize> {
    rows.iter().position(|r| match *r {
        GridRow::Cells(g, at) => groups[g].emoji
            [at..(at + PICKER_COLUMNS).min(groups[g].emoji.len())]
            .iter()
            .any(|e| e.name == name),
        GridRow::Header(_) => false,
    })
}

/// Whether row `row` shows in a viewport `height` tall scrolled to `y`.
fn row_in_view(row: usize, y: f32, height: f32) -> bool {
    let top = row as f32 * PICKER_ROW_H;
    top + PICKER_ROW_H > y && top < y + height
}

/// An emoji at `size`: the unicode character, or a custom emoji's image (a `hover_pane` box
/// while it loads or after it failed, never its name). `scope` keeps keys unique.
fn glyph(s: &State, e: &EmojiRef, size: f32, scope: &str, t: &Theme) -> El {
    if e.custom.is_none() {
        return reactions::emoji(e, size, t.text_body);
    }
    let b = el().size(size, size);
    match reactions::custom_pixels(s, e).flatten() {
        Some(px) => b
            .key(format!("emoji-image-{scope}-{}", e.name))
            .role("img")
            .label(format!(":{}:", e.name))
            .pixels_fit(&px, SurfaceFit::Fit),
        None => b
            .key(format!("emoji-box-{scope}-{}", e.name))
            .radius(PICKER_PLACEHOLDER_RADIUS)
            .fill(t.hover_pane),
    }
}

/// One tab per section. While searching they are disabled: the results replace the sections.
fn tab_row(p: &Picker, searching: bool, t: &Theme) -> El {
    row()
        .key("emoji-tabs")
        .w_full()
        .h(PICKER_TAB_H)
        .px(PICKER_PAD_X)
        // Centred: the tabs do not fill the inner width, so equal insets left and right.
        .center()
        .children(p.groups.iter().enumerate().map(|(i, g)| {
            let jump = (!searching).then(|| {
                let y = section_offset(&p.rows, i);
                move |s: &mut State, tx: &mut Tx| {
                    if let Some(p) = s.picker.as_mut() {
                        p.top = i;
                        p.pin = Some(Pin { tab: i, target: y });
                    }
                    tx.scroll_to_y(GRID_KEY, y)
                }
            });
            let tab = row()
                .key(format!("emoji-tab-{i}"))
                .role("button")
                .label(g.name)
                .size(PICKER_TAB_W, PICKER_TAB_H)
                .radius(PICKER_CELL_RADIUS)
                .center()
                .child(
                    text(g.icon)
                        .font(TextStyle::new(PICKER_TAB_ICON, 400.0))
                        .color(t.text_body),
                );
            let active = !searching && p.top == i;
            clickable(
                if active { tab.fill(t.hover_pane) } else { tab },
                t.hover_pane,
                jump,
            )
        }))
}

/// The hovered emoji and its `:name:`; empty until one is hovered.
fn footer(s: &State, p: &Picker, t: &Theme) -> El {
    let bar = row()
        .key("emoji-footer")
        .w_full()
        .h(PICKER_FOOTER_H)
        .px(PICKER_PAD_X)
        .gap(PICKER_SEARCH_PAD_X)
        .center_y()
        .border_sides([z(0.8), 0.0, 0.0, 0.0], t.divider);
    let Some(e) = &p.hovered else { return bar };
    bar.child(glyph(s, e, PICKER_FOOTER_EMOJI, "footer", t))
        .child(
            text(format!(":{}:", e.name))
                .key("emoji-footer-name")
                .font(TextStyle::new(PICKER_SEARCH_FONT, 400.0))
                .color(t.text_secondary),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(n: usize) -> EmojiGroup {
        EmojiGroup {
            name: "g",
            icon: "i",
            emoji: (0..n)
                .map(|i| EmojiRef {
                    name: format!("e{i}"),
                    unicode: None,
                    custom: None,
                })
                .collect(),
        }
    }

    /// Group 0: header + 1 row (rows 0..2), group 1: header + 2 rows (2..5), group 2: 1 + 1 (5..7).
    fn sample() -> (Vec<EmojiGroup>, Vec<GridRow>) {
        let groups = vec![group(3), group(12), group(1)];
        let rows = grid_rows(&groups);
        (groups, rows)
    }

    #[test]
    fn clamped_jump_keeps_the_clicked_tab() {
        let (_, rows) = sample();
        let target = section_offset(&rows, 2);
        let pin = Some(Pin { tab: 2, target });
        // The grid ends sooner: the offset is clamped to 3 rows, which is inside section 1.
        let max = 3.0 * PICKER_ROW_H;
        assert_eq!(section_at(&rows, max), 1);
        assert_eq!(active_after_scroll(&rows, pin, max, max), (2, pin));
        // The exact target keeps it too.
        assert_eq!(active_after_scroll(&rows, pin, target, 1e6), (2, pin));
    }

    #[test]
    fn scrolling_elsewhere_clears_the_pin() {
        let (_, rows) = sample();
        let pin = Some(Pin {
            tab: 2,
            target: section_offset(&rows, 2),
        });
        let y = section_offset(&rows, 1);
        assert_eq!(active_after_scroll(&rows, pin, y, 1e6), (1, None));
        assert_eq!(active_after_scroll(&rows, None, y, 1e6), (1, None));
    }

    #[test]
    fn row_of_finds_the_cell_row() {
        let (groups, rows) = sample();
        assert_eq!(row_of(&groups, &rows, "e0"), Some(1));
        assert_eq!(row_of(&groups, &rows, "e9"), Some(4));
        assert_eq!(row_of(&groups, &rows, "nope"), None);
    }

    #[test]
    fn row_in_view_is_the_viewport_only() {
        let h = 3.0 * PICKER_ROW_H;
        assert!(row_in_view(0, 0.0, h) && row_in_view(2, 0.0, h));
        assert!(!row_in_view(3, 0.0, h));
        // Scrolled one and a half rows: row 0 is half visible, row 1 and up show, row 5 not.
        let y = 1.5 * PICKER_ROW_H;
        assert!(row_in_view(1, y, h) && row_in_view(4, y, h));
        assert!(!row_in_view(0, y + PICKER_ROW_H, h) && !row_in_view(5, y, h));
    }
}
