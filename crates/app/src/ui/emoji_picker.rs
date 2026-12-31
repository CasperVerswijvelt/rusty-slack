//! The emoji picker popover (slack-ui.md "Emoji picker popover"): a search field, a tab row, a
//! grid of sections from `slack_core::emoji_groups` (search results replace them) and a footer
//! with the hovered emoji's `:name:`. A tab scrolls its section to the top. It shows at once and fades out over `Motion::SHORT`.
//! Opened from a message (the toolbar's Add reaction or the add pill) it adds your reaction;
//! opened from a composer it inserts `:name:` at the caret, and has a GIFs tab (`gif_picker`).
//! The arrow keys move an active cell (`nav`) while the search keeps the focus.

mod nav;

use super::edit_flow::Return;
use super::richtext_edit::{emoji_pill, styled_replace_with_pill};
use super::{
    Pane, Slot, State, bounds,
    clickable::clickable,
    format_strip::Field,
    gif_picker, icons, modal,
    pick_list::active_option,
    reactions,
    switcher::{appear_now, fade_through},
    tabs,
    theme::*,
};
use rune::{
    El, GrowthSpec, KeyEvent, ScrollPos, Spring, SurfaceFit, TextEdit, TextStyle, Transition, Tx,
    col, edit_access_opt, el, icon, row, spacer, text, text_input,
};
use rune_kit::Placement;
use slack_core::{
    Command, EmojiGroup, EmojiRef, FREQUENT, GifCommand, ListCount, ViewState, in_tone,
    picker_groups, search_emoji, spoken_emoji,
};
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
    /// The caret of an edit box, in `pane` for a message.
    Field(Field, Pane),
    /// The emoji of the status being set (the status modal).
    Status,
    /// The emoji of the open form (a section's).
    Form,
    /// One of your three one-click reactions (Preferences).
    QuickSlot(usize),
    /// What a new alias names (the "Add emoji" dialog).
    EmojiAlias,
}

/// What a composer's picker shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Tab {
    Emoji,
    Gifs,
}

/// The open picker.
pub(super) struct Picker {
    pub target: Target,
    /// Key of the element it hangs from.
    pub anchor: String,
    /// The box to give the focus back to, when it is not the target's own.
    pub(super) back: Option<Return>,
    /// Always `Emoji` unless the target is a composer.
    pub tab: Tab,
    pub search: TextEdit,
    pub gif_search: TextEdit,
    /// The GIF query core was last asked for.
    pub gif_asked: String,
    /// The GIF the arrow keys are on: Enter picks it.
    pub gif_active: Option<usize>,
    /// The GIF query last counted aloud and what was said.
    pub gif_said: Option<(String, String)>,
    /// The emoji under the pointer, for the footer.
    pub hovered: Option<EmojiRef>,
    /// The cell the arrow keys are on: Enter picks it.
    active: Option<nav::Active>,
    /// The arrows moved after the pointer did: the footer shows the active cell.
    active_last: bool,
    /// The search as last seen, and what was last said of its results.
    asked: String,
    count: ListCount,
    /// How far the grid is scrolled.
    scroll_y: f32,
    /// Brought back by a view rather than a press: the search takes the focus as it mounts.
    pub(super) focus_on_mount: bool,
    /// The sections, fixed at open (the grid builds from them on every hover).
    groups: Rc<Vec<EmojiGroup>>,
    /// The grid's rows: headers and cell rows, all `PICKER_ROW_H` tall.
    rows: Rc<Vec<GridRow>>,
    /// The section at the top of the grid, for the active tab.
    top: usize,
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
    pub fn new(target: Target, anchor: String, v: &ViewState) -> Self {
        // Taken once: the order stays while the picker is open.
        let groups = picker_groups(&v.custom_emoji, &v.frequent_emoji, PICKER_COLUMNS);
        Picker {
            target,
            anchor,
            back: None,
            tab: Tab::Emoji,
            search: TextEdit::default(),
            gif_search: TextEdit::default(),
            gif_asked: String::new(),
            gif_active: None,
            gif_said: None,
            hovered: None,
            active: None,
            active_last: false,
            asked: String::new(),
            count: ListCount::default(),
            scroll_y: 0.0,
            focus_on_mount: false,
            rows: Rc::new(grid_rows(&groups)),
            groups: Rc::new(groups),
            top: 0,
        }
    }

    /// The message the picker is for, in `pane`.
    pub fn is_for(&self, pane: Pane, ts: &str) -> bool {
        matches!(&self.target, Target::Message { pane: p, ts: t } if *p == pane && t == ts)
    }

    /// The message the picker is for, with its pane.
    pub fn message(&self) -> Option<(Pane, &str)> {
        match &self.target {
            Target::Message { pane, ts } => Some((*pane, ts)),
            Target::Composer(_)
            | Target::Field(..)
            | Target::Status
            | Target::Form
            | Target::QuickSlot(_)
            | Target::EmojiAlias => None,
        }
    }

    /// The list the picker belongs to, if it was opened from one.
    pub fn pane(&self) -> Option<Pane> {
        match self.target {
            Target::Message { pane, .. } | Target::Composer(pane) | Target::Field(_, pane) => {
                Some(pane)
            }
            Target::Status | Target::Form | Target::QuickSlot(_) | Target::EmojiAlias => None,
        }
    }

    /// It was opened from `pane`'s message box, over which it lies.
    pub(super) fn covers_composer(&self, pane: Pane) -> bool {
        matches!(self.target, Target::Composer(own) if own == pane)
    }
}

impl State {
    /// Opens the picker with an empty, focused search field.
    pub(super) fn open_picker(&mut self, target: Target, anchor: String, tx: &mut Tx) {
        self.menu = None;
        let picker = Picker::new(target, anchor, &self.view);
        self.open.msg_focus = None;
        self.picker = Some(picker);
        tx.focus(SEARCH_KEY, true);
    }

    /// Closes the picker; the focus goes back to the composer it belongs to.
    pub(super) fn close_picker(&mut self) {
        if let Some(p) = self.picker.take() {
            if matches!(p.target, Target::Composer(_)) {
                self.command(Command::Gif(GifCommand::Stop));
            }
            self.focus_picker_origin(&p);
        }
    }

    /// The focus goes back to what the picker was opened from.
    fn focus_picker_origin(&mut self, p: &Picker) {
        if p.target == Target::Status
            && let Some(m) = self.status_modal.as_mut()
        {
            m.field.focused = true;
            return;
        }
        if p.target == Target::Form {
            self.focus_form();
            return;
        }
        // A pick goes to the name field; closing goes back to "Choose emoji" by itself.
        if p.target == Target::EmojiAlias {
            return;
        }
        match (&p.target, p.back) {
            (Target::Field(f, pane), _) => self.focus_field(*pane, f),
            (Target::Message { pane, ts }, _) if pane.is_card() => self.focus_card_row(*pane, ts),
            // Preferences has the focus: no message box takes it.
            (Target::QuickSlot(_), _) => {}
            (_, Some(Return::Composer(pane))) => self.focus_composer(pane),
            (_, Some(back)) => self.restore_focus(back),
            (_, None) => self.focus_composer(p.pane().unwrap_or(self.pane(Slot::Channel))),
        }
    }

    /// Picks emoji `e`: a reaction toggle on a message, `:name:` in a composer, or the status's.
    fn pick_emoji(&mut self, e: &EmojiRef) {
        let Some(p) = self.picker.take() else { return };
        // The chosen three are stored plain; everything else takes your skin tone.
        let e = &match p.target {
            Target::QuickSlot(_) | Target::EmojiAlias => e.clone(),
            _ => in_tone(e, self.view.skin_tone, &self.view.custom_emoji),
        };
        let name = e.name.as_str();
        match &p.target {
            Target::Message { pane, ts } => {
                // As the one-click buttons: yours in another skin tone is taken back.
                let row = self.message_in(*pane, ts);
                let mine = row.and_then(|m| m.own_reaction(name)).map(str::to_string);
                self.toggle_reaction(*pane, ts, mine.as_deref().unwrap_or(name))
            }
            Target::Composer(pane) => {
                if let Some(id) = self.pane_info(*pane).map(|p| p.id) {
                    let (pill, label) = emoji_pill(e);
                    let edit = self.composer_mut(&id);
                    let (a, b) = edit.range();
                    styled_replace_with_pill(edit, a..b, pill, &label);
                    self.draft_edited(&id);
                }
            }
            Target::Field(f, _) => {
                let (pill, label) = emoji_pill(e);
                if let Some(edit) = self.field_mut(f) {
                    let (a, b) = edit.range();
                    styled_replace_with_pill(edit, a..b, pill, &label);
                }
            }
            Target::Status => self.set_status_emoji(e.clone()),
            Target::Form => self.set_form_emoji(name.to_string()),
            Target::QuickSlot(at) => self.set_quick_slot(*at, name),
            Target::EmojiAlias => self.set_emoji_alias(e.clone()),
        }
        self.focus_picker_origin(&p);
    }

    /// The pointer entered or left emoji `name`'s cell.
    fn hover_emoji(&mut self, e: &EmojiRef, on: bool) {
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        if on {
            p.hovered = Some(e.clone());
            p.active_last = false;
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
            self.pick_emoji(&first);
        }
    }
}

/// What Rune keeps between an anchored surface and the window's edge.
const WINDOW_MARGIN: f32 = 8.0;

/// The picker and nothing else, while one is open. `over_modals` asks for the one the form or
/// Preferences opened, which lies over that modal; the others lie under every modal but their own.
pub(super) fn popover(s: &State, t: &Theme, over_modals: bool) -> Option<El> {
    let p = s.picker.as_ref()?;
    let over = matches!(
        p.target,
        Target::Form | Target::QuickSlot(_) | Target::EmojiAlias
    );
    if over != over_modals {
        return None;
    }
    let (label, id, content) = match p.tab {
        Tab::Emoji => ("Emoji picker", "picker-emoji", emoji_body(s, p, t)),
        Tab::Gifs => ("GIF picker", "picker-gifs", gif_picker::body(s, p, t)),
    };
    let content = col().w_full().h_full().children(content);
    let gifs = matches!(p.target, Target::Composer(_)) && s.view.gifs_allowed;
    let kinds = gifs.then(|| kind_row(p.tab, t));
    let kinds_h = if kinds.is_some() { PICKER_KIND_H } else { 0.0 };
    let surface = bounds::surface(col().key("emoji-picker"))
        // It opens with its content; only a tab switch fades through.
        .mount_whole()
        .role("dialog")
        .label(label)
        .w(PICKER_W)
        .radius(PICKER_RADIUS)
        .fill(t.pane_bg_raised)
        .border(z(0.8), t.popup_ring)
        .children(kinds)
        .child(fade_through(id, content).w_full().grow(1.0).min_h(0.0))
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.close_picker());
    let full = kinds_h + PICKER_H + PICKER_FOOTER_H;
    // A window too low for the whole picker: it takes the window's height, over what it was
    // opened from, not only the room beside that.
    let room = s.frame.window_h - bounds::top(t) - 2.0 * WINDOW_MARGIN;
    let low = s.frame.window_h > 0.0 && full > room;
    let (side, h) = match low {
        true => (Placement::TopStart, room),
        false => (Placement::BottomStart, full),
    };
    let placed = bounds::placed(side)
        .gap(z(4.0))
        .fit(!low)
        .apply(surface.h(h), &p.anchor);
    Some(appear_now(placed))
}

/// The "Emoji" and "GIFs" tabs over a composer's picker.
fn kind_row(on: Tab, t: &Theme) -> El {
    let tab = |tab: Tab, key: &str, name: &'static str, glyph| {
        let active = tab == on;
        let ink = if active {
            t.text_strong
        } else {
            t.text_secondary
        };
        let label = row()
            .grow(1.0)
            .gap(PICKER_KIND_GAP)
            .center_y()
            .child(icon(glyph, PICKER_KIND_ICON).color(ink))
            .child(
                text(name)
                    .font(TextStyle::new(PICKER_KIND_FONT, 700.0))
                    .color(ink),
            );
        tabs::tab(
            format!("picker-kind-{key}"),
            name,
            active,
            PICKER_KIND_H,
            label,
            move |s: &mut State| s.show_picker_tab(tab),
            t,
        )
        .px(PICKER_KIND_GAP)
    };
    row()
        .key("picker-kinds")
        .role("tablist")
        .w_full()
        .h(PICKER_KIND_H)
        .px(PICKER_KIND_GAP)
        .border_sides([0.0, 0.0, z(0.8), 0.0], t.divider)
        .child(tab(Tab::Emoji, "emoji", "Emoji", &icons::EMOJI_20))
        .child(tab(Tab::Gifs, "gifs", "GIFs", &icons::GIF_20))
}

/// The box around the picker's search `field`.
pub(super) fn search_box(field: El, t: &Theme) -> El {
    row()
        .w_full()
        .h(PICKER_SEARCH_H)
        .px(PICKER_SEARCH_PAD_X)
        .gap(PICKER_SEARCH_PAD_X / 2.0)
        .radius(PICKER_SEARCH_RADIUS)
        .border(z(0.8), t.composer_border)
        .focus_within_ring(z(0.8), 0.0, t.focus_ring)
        .center_y()
        .child(icon(&icons::SEARCH_16, PICKER_SEARCH_ICON).color(t.text_tertiary))
        .child(field)
}

/// The Emoji tab: the search, the section tabs, the grid and the footer.
fn emoji_body(s: &State, p: &Picker, t: &Theme) -> Vec<El> {
    let searching = !query(&p.search.text).is_empty();
    let found = searching.then(|| {
        let q = query(&p.search.text);
        search_emoji(q, PICKER_LIMIT, &s.view.custom_emoji)
    });
    // No grid to point at while nothing matches.
    let listed = found.as_ref().is_none_or(|f| !f.is_empty());
    let field = text_input(&p.search, TextStyle::new(PICKER_SEARCH_FONT, 400.0))
        .key(SEARCH_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Search emoji", t.text_tertiary)
        .no_focus_ring()
        .label("Search emoji")
        // The grid's owner: a reader follows the arrows from here.
        .role("combobox")
        .expanded(listed)
        .on_mount({
            let take = p.focus_on_mount;
            move |_: &mut State, tx: &mut Tx| {
                if take {
                    tx.focus(SEARCH_KEY, true);
                } else {
                    // Spares the view build Rune makes for a mount that changed something.
                    tx.live_only();
                }
            }
        })
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.picker.as_mut().map(|p| &mut p.search)
        }))
        .on_input_change(|s: &mut State, tx: &mut Tx| s.picker_searched(tx))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| s.picker_key(ev, tx))
        .on_submit(|s: &mut State, _: &mut Tx| s.picker_submit());
    let field = match listed {
        true => field.controls(GRID_KEY),
        false => field,
    };
    let search = search_box(field, t);
    let tabs = tab_row(p, searching, t);
    let t = *t;
    // Among search results it is wherever its name is now.
    let active = p.active.as_ref().and_then(|a| match &found {
        Some(found) => a.found_at(found),
        None => Some(a.cell()),
    });
    let shown_active = p.active.as_ref().filter(|_| active.is_some());
    let focused = p.search.focused;
    // `at`: the cell's row in the grid and its column.
    // `group`: keeps apart the keys of an emoji that is also "Frequently used".
    let cell = move |s: &State, e: &EmojiRef, at: (usize, usize), group: &str| {
        let picked = e.clone();
        let hovered = e.clone();
        let on = active == Some(at);
        let key = match group {
            FREQUENT => format!("emoji-frequent-{}", e.name),
            _ => format!("emoji-{}", e.name),
        };
        let mut frame = row()
            .key(key)
            .role("option")
            .label(spoken_emoji(&e.name))
            .size(PICKER_CELL_W, PICKER_CELL_H)
            .radius(PICKER_CELL_RADIUS)
            .center()
            .child(glyph(s, &shown(s, e), PICKER_EMOJI, "pick", &t));
        if on {
            frame = frame.fill(t.hover_pane).border(2.0, t.accent_blue);
        }
        clickable(
            active_option(frame, on, focused),
            t.hover_pane,
            Some(move |s: &mut State| s.pick_emoji(&picked)),
        )
        // Not a Tab stop: the arrows move over the cells from the search field.
        .focusable(false)
        .on_hover_change(move |s: &mut State, on: bool, _: &mut Tx| s.hover_emoji(&hovered, on))
    };
    let grid = if let Some(found) = found {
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
                        .children(
                            chunk
                                .iter()
                                .enumerate()
                                .map(|(c, e)| cell(s, e, (i, c), "")),
                        )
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
                if let Some(p) = s.picker.as_mut() {
                    p.scroll_y = pos.offset[1];
                    let at = section_at(&p.rows, pos.offset[1]);
                    if at != p.top {
                        p.top = at;
                        return;
                    }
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
                                row().pb(PICKER_CELL_GAP).gap(PICKER_CELL_GAP).children(
                                    groups[g].emoji[at..end]
                                        .iter()
                                        .enumerate()
                                        .map(|(c, e)| cell(s, e, (i, c), groups[g].name)),
                                )
                            }
                        },
                    ),
            )
    };
    let footer = footer(s, p, shown_active.map(|a| &a.emoji), &t);
    let search = col()
        .w_full()
        .px(PICKER_PAD_X)
        .pt(PICKER_PAD_TOP)
        .pb(PICKER_PAD_BOTTOM)
        .child(search);
    vec![search, tabs, grid, footer]
}

/// Key of the scrolling grid.
const GRID_KEY: &str = "emoji-grid";

/// The scrolling grid frame.
fn scroller() -> El {
    let frame = col()
        .key(GRID_KEY)
        .role("listbox")
        .label("Emoji")
        .w_full()
        .grow(1.0)
        .pl(PICKER_GRID_PAD_L);
    bounds::scrolling(frame)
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

/// `e` as the picker draws it: in your skin tone.
fn shown(s: &State, e: &EmojiRef) -> EmojiRef {
    in_tone(e, s.view.skin_tone, &s.view.custom_emoji)
}

/// An emoji at `size`: the unicode character, or a custom emoji's image (a `hover_pane` box
/// while it loads or after it failed, never its name). `scope` keeps keys unique.
pub(super) fn glyph(s: &State, e: &EmojiRef, size: f32, scope: &str, t: &Theme) -> El {
    if e.custom.is_none() {
        return reactions::emoji(e, size, t.text_body);
    }
    let b = el().size(size, size);
    match reactions::custom_pixels(s, e, size).flatten() {
        Some(px) => b
            .key(format!("emoji-image-{scope}-{}", e.name))
            .role("img")
            .label(format!(":{}:", e.name))
            .pixels_fit(&px, SurfaceFit::Fit),
        None => b
            .key(format!("emoji-box-{scope}-{}", e.name))
            .radius(PICKER_PLACEHOLDER_RADIUS)
            .fill(t.hover_pane)
            // Gone as the image lands, as the avatar's initial.
            .transition(Transition::none()),
    }
}

/// One tab per section. While searching they are disabled: the results replace the sections.
fn tab_row(p: &Picker, searching: bool, t: &Theme) -> El {
    row()
        .key("emoji-tabs")
        .w_full()
        .h(PICKER_TAB_H)
        // Eleven tabs take nearly the whole width.
        .px(z(2.0))
        // Centred: the tabs do not fill the inner width, so equal insets left and right.
        .center()
        .children(p.groups.iter().enumerate().map(|(i, g)| {
            let jump = (!searching).then(|| {
                let y = section_offset(&p.rows, i);
                move |s: &mut State, tx: &mut Tx| {
                    if let Some(p) = s.picker.as_mut() {
                        p.active = None;
                    }
                    tx.scroll_to_y(GRID_KEY, y)
                }
            });
            let active = !searching && p.top == i;
            let tab = row()
                .key(format!("emoji-tab-{i}"))
                .role("button")
                .label(g.name)
                .a11y_selected(active)
                .size(PICKER_TAB_W, PICKER_TAB_H)
                .radius(PICKER_CELL_RADIUS)
                .center()
                .child(
                    text(g.icon)
                        .font(TextStyle::new(PICKER_TAB_ICON, 400.0))
                        .color(t.text_body),
                );
            clickable(
                if active { tab.fill(t.hover_pane) } else { tab },
                t.hover_pane,
                jump,
            )
        }))
}

/// The hovered or active emoji, whichever changed last, with its `:name:` (nothing until there
/// is one), and "Add emoji".
fn footer(s: &State, p: &Picker, active: Option<&EmojiRef>, t: &Theme) -> El {
    let bar = row()
        .key("emoji-footer")
        .w_full()
        .h(PICKER_FOOTER_H)
        .px(PICKER_PAD_X)
        .gap(PICKER_SEARCH_PAD_X)
        .center_y()
        .border_sides([z(0.8), 0.0, 0.0, 0.0], t.divider);
    let hovered = p.hovered.as_ref();
    let hovered = match p.active_last {
        true => active.or(hovered),
        false => hovered.or(active),
    };
    let face = hovered.map(|e| glyph(s, &shown(s, e), PICKER_FOOTER_EMOJI, "footer", t));
    let name = hovered.map(|e| {
        text(format!(":{}:", e.name))
            .key("emoji-footer-name")
            .font(TextStyle::new(PICKER_SEARCH_FONT, 400.0))
            .color(t.text_secondary)
            .truncate()
            .min_w(0.0)
            .shrink()
    });
    // Not where the dialog itself asks for an emoji.
    let add = (s.view.emoji_add.available && p.target != Target::EmojiAlias).then(|| {
        modal::button(
            "picker-add-emoji",
            "Add emoji",
            modal::Kind::Outline,
            modal::SMALL,
            t,
            |s: &mut State, tx: &mut Tx| s.open_emoji_add(tx),
        )
    });
    bar.children(face)
        .children(name)
        .child(spacer())
        .children(add)
}
