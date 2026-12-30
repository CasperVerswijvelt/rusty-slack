//! Only the sidebar rows in or near what shows are built. A run of rows outside stands as one
//! spacer of its height, so the scroll bar, folds, drags and offsets stay as with every row.
//! Headers, the top items and each section's first and last row are always there, as are the rows
//! the keyboard, a menu or a drag stands on: the toolkit's arrows, Home and End need them.
//! Rows beyond those that a fold or a filter shows or hides ease together, as one gap in a fold.

use super::{
    Slot, State, arrange_drag,
    channel_browser::ADD_CHANNELS_KEY,
    folds::row_fold,
    geometry::*,
    motion::Motion,
    sidebar::{add_channels_row, channel_row, top_look, whole_fold},
    theme::Theme,
};
use rune::{El, Key, KeyEvent, Mods, ScrollPos, Transition, Tx, el};
use slack_core::{
    ChannelRow, SectionKind, SidebarSection, Status, TypeSelect, ViewKind, ViewState, composer_key,
};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};

/// The least room built above and below the viewport.
const LEAST_OVERSCAN: f32 = 400.0;

#[derive(Default)]
pub(super) struct SidebarWindow {
    /// The list's scroll offset and height, as last reported or as about to be.
    offset: Cell<f32>,
    viewport: Option<f32>,
    /// The window's height, assumed for the list's until that is reported.
    pub(super) window_h: Cell<f32>,
    /// From where to where the last view built rows.
    built: Cell<[f32; 2]>,
    /// The row the keyboard or pointer focused last.
    pub(super) focus: Option<String>,
    /// The row with the keyboard's focus, also under its own menu: held like a hovered one, and
    /// when it leaves the list its neighbour takes the focus.
    pub(super) keyed: Option<String>,
    typed: TypeSelect,
    /// The rows that move with their section's far rows, by their own fold: that fold's id.
    riding: HashMap<String, String>,
}

impl SidebarWindow {
    fn height(&self) -> f32 {
        self.viewport.unwrap_or(self.window_h.get())
    }

    fn overscan(&self) -> f32 {
        self.height().max(LEAST_OVERSCAN)
    }

    /// The stretch of the list's content to build rows for, noted as built.
    pub(super) fn band(&self) -> Band {
        let over = self.overscan();
        let offset = self.offset.get();
        let band = Band {
            from: offset - over,
            to: offset + self.height() + over,
        };
        self.built.set([band.from, band.to]);
        band
    }

    /// The list left the tree: it comes back at its top.
    pub(super) fn unmounted(&self) {
        self.offset.set(0.0);
    }

    /// The list is about to scroll the item at `y` into view: build for there.
    fn reveal(&self, y: f32) {
        let (at, h) = (self.offset.get(), self.height());
        self.offset
            .set(at.clamp((y + SIDEBAR_ROW_H - h).min(y), y).max(0.0));
    }
}

#[derive(Clone, Copy)]
pub(super) struct Band {
    from: f32,
    to: f32,
}

impl Band {
    /// Whether a row with its top at `y` is in the band.
    fn holds(&self, y: f32) -> bool {
        y + SIDEBAR_ROW_H > self.from && y < self.to
    }
}

/// The room `rows` rows that are not built take.
fn gap(key: String, rows: usize) -> El {
    el().key(key)
        .w_full()
        .h(rows as f32 * SIDEBAR_ROW_H)
        .transition(Transition::none())
}

/// The height of the top items and the rule under them.
fn top_height(v: &ViewState) -> f32 {
    match v.top_items.len() {
        0 => 0.0,
        n => n as f32 * SIDEBAR_ROW_H + SIDEBAR_RULE_GAP_ABOVE + SIDEBAR_RULE_GAP_BELOW + HAIRLINE,
    }
}

impl State {
    /// The conversations of `v` near what shows, with the rows `drawn` there.
    fn rows_near<'a>(
        &self,
        v: &'a ViewState,
        drawn: impl Fn(&ChannelRow) -> bool,
    ) -> HashSet<&'a str> {
        let [from, to] = self.sidebar_window.built.get();
        let mut at = Cursor::new(v, Band { from, to });
        let mut near = HashSet::new();
        for sec in &v.sections {
            at.header();
            for r in sec.rows.iter().filter(|r| drawn(r)) {
                if at.row(false) {
                    near.insert(r.id.as_str());
                }
            }
            at.add_row(sec, false);
        }
        near
    }

    /// A row that goes out of or comes into sight folds, unless the data is only now loading; a
    /// section collapsed or expanded folds those it hides or shows, and turns its caret with
    /// them. `held` is the hold before this view.
    pub(super) fn fold_sections(
        &mut self,
        before: &ViewState,
        held: &HashMap<String, String>,
        tx: &mut Tx,
    ) {
        let after = self.view.clone();
        self.drop_gone();
        if std::ptr::eq(before, &*after) || before.team_id != after.team_id {
            return;
        }
        self.hand_focus_on(before, held, tx);
        if Motion::reduced() {
            return;
        }
        let loaded = before.status != Status::Loading && after.status != Status::Loading;
        let mut riding = std::mem::take(&mut self.sidebar_window.riding);
        riding.retain(|_, far| self.fold_moving(far));
        self.sidebar_window.riding = riding;
        let near = (
            self.rows_near(before, |r| !r.out_of_sight || held.contains_key(&r.id)),
            self.rows_near(&after, |r| self.row_drawn(r)),
        );
        for b in &before.sections {
            let id = self.drawn_as(&b.id).to_string();
            let mut sections = after.sections.iter();
            let Some(a) = sections.find(|a| self.drawn_as(&a.id) == id) else {
                continue;
            };
            let turned = a.collapsed != b.collapsed;
            if turned {
                self.fold_flips(&id, tx);
            }
            if turned || loaded {
                let was: HashMap<&str, bool> = b
                    .rows
                    .iter()
                    .map(|r| {
                        let drawn = !r.out_of_sight || held.contains_key(&r.id);
                        (r.id.as_str(), drawn)
                    })
                    .collect();
                let mut far = false;
                for r in &a.rows {
                    let now = self.row_drawn(r);
                    if was.get(r.id.as_str()).is_none_or(|d| *d == now) {
                        continue;
                    }
                    let fold = row_fold(&id, &r.id);
                    // Rows far from what shows ease as one.
                    if near.0.contains(r.id.as_str()) || near.1.contains(r.id.as_str()) {
                        self.sidebar_window.riding.remove(&fold);
                        self.fold_flips(&fold, tx);
                    } else {
                        self.sidebar_window.riding.insert(fold, far_fold(&id));
                        far = true;
                    }
                }
                if far {
                    self.fold_flips(&far_fold(&id), tx);
                }
            }
        }
        if loaded {
            self.fold_top(before, tx);
            self.fold_gone_or_new(before, held, tx);
        }
    }

    pub(super) fn sidebar_scrolled(&mut self, at: ScrollPos, tx: &mut Tx) {
        let w = &mut self.sidebar_window;
        w.offset.set(at.offset[1]);
        w.viewport = Some(at.viewport[1]);
        // Rebuilt only when what shows gets within half the overscan of an end of what is built.
        let margin = w.overscan() / 2.0;
        let [from, to] = w.built.get();
        let offset = w.offset.get();
        let above = from <= 0.0 || offset - margin >= from;
        if above && offset + w.height() + margin <= to {
            tx.live_only();
        }
    }

    pub(super) fn sidebar_row_focused(&mut self, id: &str, focused: bool, tx: &mut Tx) {
        if focused {
            self.sidebar_window.keyed = tx.focus_visible().then(|| id.to_string());
        } else if self.sidebar_window.keyed.as_deref() == Some(id) && self.menu_target() != Some(id)
        {
            self.sidebar_window.keyed = None;
            if self.hold.rows.contains_key(id) {
                self.release_hold(tx);
                return;
            }
        }
        if focused && self.sidebar_window.focus.as_deref() != Some(id) {
            self.sidebar_window.focus = Some(id.to_string());
        } else {
            tx.live_only();
        }
    }

    /// A menu closed. Unless the focus came back to the keyed row, or a dialog will give it
    /// back, the row is keyed no longer.
    pub(super) fn sidebar_menu_closed(&mut self, tx: &Tx) {
        let keyed = self.sidebar_window.keyed.as_deref();
        if self.menu.is_none()
            && !self.modal_open()
            && keyed.is_some_and(|k| tx.focused() != Some(k))
        {
            self.sidebar_window.keyed = None;
        }
    }

    /// The keyed row left the list (left, closed): the next one still drawn takes the focus,
    /// else the one before, else the message box. `held` is the hold before this view.
    fn hand_focus_on(&mut self, before: &ViewState, held: &HashMap<String, String>, tx: &mut Tx) {
        let Some(keyed) = self.sidebar_window.keyed.clone() else {
            return;
        };
        let after = self.view.clone();
        let drawn: HashSet<&str> = (after.sections.iter().flat_map(|s| &s.rows))
            .filter(|r| self.row_drawn(r))
            .map(|r| r.id.as_str())
            .collect();
        if drawn.contains(keyed.as_str()) {
            return;
        }
        let was: Vec<&str> = (before.sections.iter().flat_map(|s| &s.rows))
            .filter(|r| !r.out_of_sight || held.contains_key(&r.id))
            .map(|r| r.id.as_str())
            .collect();
        let Some(at) = was.iter().position(|id| *id == keyed) else {
            return;
        };
        self.sidebar_window.keyed = None;
        let mut near = was[at + 1..].iter().chain(was[..at].iter().rev());
        let next = near.find(|id| drawn.contains(**id));
        let mut items = items(self);
        match next.and_then(|id| items.iter().position(|i| i.key == *id)) {
            Some(to) => self.reveal_and_focus(items.swap_remove(to), tx),
            None => self.focus_composer(self.pane(Slot::Channel)),
        }
    }

    /// Typing goes to the next item that starts with it, and Home and End to the ends: built or
    /// not, with the rows there drawn in the same frame.
    pub(super) fn sidebar_typed(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let command = Mods {
            shift: false,
            ..ev.mods
        } != Mods::NONE;
        let text = match &ev.key {
            Key::Text(t) if !(t.trim().is_empty() || command) => t,
            key => {
                self.sidebar_window.typed.reset();
                let mut items = items(self);
                let to = match key {
                    Key::Home if !command => (!items.is_empty()).then(|| items.remove(0)),
                    Key::End if !command => items.pop(),
                    _ => None,
                };
                return to.map(|to| self.jump(to, tx)).is_some();
            }
        };
        let mut items = items(self);
        let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
        let from = tx
            .focused()
            .and_then(|at| items.iter().position(|i| i.key == at));
        let now = tx.clock();
        if let Some(to) = self.sidebar_window.typed.typed(text, now, from, &labels) {
            self.jump(items.swap_remove(to), tx);
        }
        // Also with no match: the toolkit's own type-select has not seen the letters before.
        true
    }

    /// Moves the focus off the top item of `kind`, which is about to go: to the next one, else
    /// the previous, else the first row.
    pub(super) fn leave_top_item(&mut self, kind: ViewKind, tx: &mut Tx) {
        let tops = self.view_state().top_items.len();
        let mut items = items(self);
        let key = format!("top-{}", top_look(kind).0);
        let Some(at) = items.iter().position(|i| i.key == key) else {
            return;
        };
        let to = match at {
            _ if at + 1 < tops => at + 1,
            0 => 1,
            _ => at - 1,
        };
        if to < items.len() {
            self.jump(items.swap_remove(to), tx);
        }
    }

    /// Focuses `to` and scrolls to it, the window set there first: the list reports its new
    /// offset only after painting.
    fn jump(&mut self, to: Item, tx: &mut Tx) {
        tx.instant();
        self.reveal_and_focus(to, tx);
    }

    fn reveal_and_focus(&mut self, to: Item, tx: &mut Tx) {
        self.sidebar_window.reveal(to.y);
        self.sidebar_window.focus = Some(to.key.clone());
        tx.scroll_into_view(to.key.clone());
        tx.focus(to.key, true);
    }
}

/// The view's sections, and those still folding away in their places: each with whether it is
/// still in the view.
pub(super) fn shown_sections(s: &State) -> Vec<(&SidebarSection, bool)> {
    let mut out: Vec<(&SidebarSection, bool)> = (s.view_state().sections.iter())
        .map(|sec| (sec, true))
        .collect();
    for gone in s.hold.gone_sections.iter().rev() {
        if s.fold_moving(&whole_fold(s, &gone.section)) {
            let at = gone.at.min(out.len());
            out.insert(at, (&gone.section, false));
        }
    }
    out
}

/// Where the next item starts: with the rows on the move left out, and with them whole. The one
/// place the list's heights add up.
pub(super) struct Cursor {
    without: f32,
    with: f32,
    band: Band,
}

impl Cursor {
    /// At the first section of `v`.
    pub(super) fn new(v: &ViewState, band: Band) -> Self {
        let top = top_height(v);
        Cursor {
            without: top,
            with: top,
            band,
        }
    }

    fn pass(&mut self, height: f32) {
        self.without += height;
        self.with += height;
    }

    /// Passes a section's header; its top.
    fn header(&mut self) -> f32 {
        let y = self.with + SECTION_HEADER_GAP;
        self.pass(SECTION_HEADER_GAP + SECTION_HEADER_H);
        y
    }

    /// Passes a row; whether it is in the band.
    fn row(&mut self, moving: bool) -> bool {
        let shown = self.band.holds(self.with) || (!moving && self.band.holds(self.without));
        self.with += SIDEBAR_ROW_H;
        if !moving {
            self.without += SIDEBAR_ROW_H;
        }
        shown
    }

    /// Passes the "Add channels" row that ends the Channels section, if `sec` has it: open or
    /// `moving`. Its top.
    fn add_row(&mut self, sec: &SidebarSection, moving: bool) -> Option<f32> {
        let there = sec.kind == SectionKind::Channels && (!sec.collapsed || moving);
        there.then(|| {
            let y = self.with;
            self.pass(SIDEBAR_ROW_H);
            y
        })
    }
}

/// A row's place in its section.
#[derive(Clone, Copy)]
struct Place<'a> {
    row: &'a ChannelRow,
    drawn: bool,
    moving: bool,
    /// Its fold is still as it was, before it turns.
    waits: bool,
    /// It moves with the section's far rows.
    rides: bool,
    /// The row left the list and folds away.
    gone: bool,
}

impl Place<'_> {
    /// In the list to stay: the keyboard reaches it and a screen reader counts it.
    fn stays(&self) -> bool {
        self.drawn && !self.gone
    }
}

/// The fold of the rows of `section` far from what shows.
fn far_fold(section: &str) -> String {
    format!("far:{section}")
}

/// The fold row `row` of `section` moves in, and whether that is the far rows' one.
fn fold_of(s: &State, section: &str, row: &str) -> (String, bool) {
    let own = row_fold(section, row);
    match s.sidebar_window.riding.get(&own) {
        Some(far) if s.fold_moving(far) => (far.clone(), true),
        _ => (own, false),
    }
}

/// The section's rows that are drawn or on the move, in order. `section` as drawn.
fn places<'a>(s: &'a State, section: &str, sec: &'a SidebarSection) -> Vec<Place<'a>> {
    let folding = !s.folding.is_empty();
    let place = |r: &'a ChannelRow, drawn: bool, gone: bool| {
        let (mut moving, mut waits, mut rides) = (false, false, false);
        if folding {
            let fold;
            (fold, rides) = fold_of(s, section, &r.id);
            (moving, waits) = (s.fold_moving(&fold), s.fold_waits(&fold));
        }
        (drawn || moving).then_some(Place {
            row: r,
            drawn,
            moving,
            waits,
            rides,
            gone,
        })
    };
    let mut places: Vec<Option<Place>> = (sec.rows.iter())
        .map(|r| place(r, s.row_drawn(r), false))
        .collect();
    // From the last: each place was taken with the rows before it still there.
    for gone in s.hold.gone.iter().rev().filter(|g| g.section == section) {
        if let Some(p) = place(&gone.row, false, true) {
            places.insert(gone.at.min(places.len()), Some(p));
        }
    }
    places.into_iter().flatten().collect()
}

/// The places to build wherever the list is scrolled: the first and last row, and the rows the
/// open conversation, the keyboard, a menu or a drag stands on, with their neighbours.
fn kept(s: &State, places: &[Place], selected: Option<&str>) -> HashSet<usize> {
    let stays = || (0..places.len()).filter(|&i| places[i].stays());
    let mut out: HashSet<usize> = stays().next().into_iter().collect();
    out.extend(stays().next_back());
    // Also the ends of what folds: a row built only once its fold has turned back would start
    // shut, and what follows would jump by its height.
    let there = || (0..places.len()).filter(|&i| !places[i].gone);
    out.extend(there().next());
    out.extend(there().next_back());
    let marks = [
        selected,
        s.sidebar_window.focus.as_deref(),
        s.menu_target(),
        s.arrange.dragged_row(),
    ];
    if marks.iter().any(Option::is_some) {
        for (i, p) in places.iter().enumerate() {
            if marks.contains(&Some(p.row.id.as_str())) {
                out.extend(i.saturating_sub(1)..(i + 2).min(places.len()));
            }
        }
    }
    out
}

/// The section's rows, each in a fold of its own; a run of them out of sight is one gap. A row
/// that is not drawn and not moving builds nothing: its fold mounts as it was, one frame before
/// it turns (`State::fold_mounts`).
pub(super) fn section_rows(
    s: &State,
    sec: &SidebarSection,
    selected: Option<&str>,
    at: &mut Cursor,
    t: &Theme,
) -> Vec<El> {
    let id = s.drawn_as(&sec.id);
    at.header();
    let places = places(s, id, sec);
    let kept = kept(s, &places, selected);
    let count = places.iter().filter(|p| p.stays()).count();
    let waits = s.fold_waits(&far_fold(id));
    let (mut out, mut skipped, mut position) = (Vec::new(), Skipped::default(), 0);
    for (i, p) in places.iter().enumerate() {
        position += usize::from(p.stays());
        let shown = at.row(p.moving);
        if !shown && !kept.contains(&i) {
            match (p.rides, p.drawn) {
                (true, true) => skipped.arriving += 1,
                (true, false) => skipped.leaving += 1,
                // One on the move counts while its fold is open.
                _ => skipped.still += usize::from(!p.moving || p.drawn != p.waits),
            }
            continue;
        }
        std::mem::take(&mut skipped).push(&mut out, id, &p.row.id, waits);
        let selected = !p.gone && selected == Some(p.row.id.as_str());
        let row = sidebar_row(s, id, p, selected, position, count, t);
        out.push(if p.gone { row.inert() } else { row });
    }
    skipped.push(&mut out, id, "end", waits);
    // Slack ends the Channels section with its "Add channels" row, which folds too.
    if at.add_row(sec, s.fold_moving(id)).is_some() {
        out.push(super::switcher::fold(
            format!("fold-{id}-add"),
            sec.collapsed == s.fold_waits(id),
            add_channels_row(s, t),
        ));
    }
    out
}

/// The rows not built between two that are.
#[derive(Default)]
struct Skipped {
    still: usize,
    /// Far rows on their way in, and out.
    arriving: usize,
    leaving: usize,
}

impl Skipped {
    /// Their room in `out`, before row `next` of section `id`. `waits` as the far fold.
    fn push(self, out: &mut Vec<El>, id: &str, next: &str, waits: bool) {
        if self.still > 0 {
            out.push(gap(format!("gap-{id}-{next}"), self.still));
        }
        // One key for both ways, so a fold turned back eases on from where it is. A run with
        // rows going both ways has a second.
        let mut key = format!("far-{id}-{next}");
        for (rows, open) in [(self.arriving, !waits), (self.leaving, waits)] {
            if rows > 0 {
                let gap = gap(format!("{key}-gap"), rows);
                out.push(super::switcher::fold(key.clone(), open, gap));
                key.push_str("-too");
            }
        }
    }
}

/// Row `r`, the `position`th of `count`, in its fold. `section` as drawn.
#[allow(clippy::too_many_arguments)]
fn sidebar_row(
    s: &State,
    section: &str,
    p: &Place,
    selected: bool,
    position: usize,
    count: usize,
    t: &Theme,
) -> El {
    let (r, drawn) = (p.row, p.drawn);
    let id = r.id.clone();
    let mut row = channel_row(s, r, selected, t)
        .on_focus_change(move |s: &mut State, f, tx| s.sidebar_row_focused(&id, f, tx));
    if drawn {
        row = row.position_in_set(position, count);
    }
    super::switcher::fold(
        format!("fold-row-{section}-{}", r.id),
        drawn != p.waits,
        arrange_drag::row_source(s, r, row),
    )
}

struct Item {
    key: String,
    /// What it reads as.
    label: String,
    y: f32,
}

/// Every item of the list in order, built or not.
fn items(s: &State) -> Vec<Item> {
    let v = s.view_state();
    let item = |key: String, label: String, y: f32| Item { key, label, y };
    let mut out: Vec<Item> = (v.top_items.iter().enumerate())
        .map(|(n, i)| {
            let key = format!("top-{}", top_look(i.kind).0);
            item(key, i.title.clone(), n as f32 * SIDEBAR_ROW_H)
        })
        .collect();
    // Only places are read: no band.
    let mut at = Cursor::new(v, Band { from: 0.0, to: 0.0 });
    for (sec, there) in shown_sections(s) {
        if !there {
            continue;
        }
        let y = at.header();
        if sec.kind != SectionKind::Vip {
            let key = format!("section-header-{}", sec.id);
            out.push(item(key, sec.title.clone(), y));
        }
        let places = places(s, s.drawn_as(&sec.id), sec);
        for p in places.iter().filter(|p| p.stays()) {
            let recording = s.recording_unsent(&composer_key(&p.row.id, None));
            let label = p.row.spoken_label(recording);
            out.push(item(p.row.id.clone(), label, at.with));
            at.row(false);
        }
        if let Some(y) = at.add_row(sec, false) {
            out.push(item(ADD_CHANNELS_KEY.into(), "Add channels".into(), y));
        }
    }
    out
}
