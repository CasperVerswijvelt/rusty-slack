//! Only the sidebar rows in or near what shows are built. A run of rows outside stands as one
//! spacer of its height, so the scroll bar, folds, drags and offsets stay as with every row.
//! Headers, the top items and each section's first and last row are always there, as are the rows
//! the keyboard, a menu or a drag stands on: the toolkit's arrows, Home and End need them.

use super::{
    State, arrange_drag,
    channel_browser::ADD_CHANNELS_KEY,
    folds::row_fold,
    geometry::*,
    sidebar::{add_channels_row, channel_row, top_look, whole_fold},
    theme::Theme,
};
use rune::{El, Key, KeyEvent, ScrollPos, Transition, Tx, el};
use slack_core::{ChannelRow, SectionKind, SidebarSection, TypeSelect, ViewState, composer_key};
use std::cell::Cell;
use std::collections::HashSet;

/// The least room built above and below the viewport.
const LEAST_OVERSCAN: f32 = 400.0;

#[derive(Default)]
pub(super) struct SidebarWindow {
    /// The list's scroll offset and height, as last reported.
    offset: f32,
    viewport: Option<f32>,
    /// The window's height, assumed for the list's until that is reported.
    pub(super) window_h: Cell<f32>,
    /// From where to where the last view built rows.
    built: Cell<[f32; 2]>,
    /// The row the keyboard or pointer focused last.
    pub(super) focus: Option<String>,
    typed: TypeSelect,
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
        let band = Band {
            from: self.offset - over,
            to: self.offset + self.height() + over,
        };
        self.built.set([band.from, band.to]);
        band
    }
}

#[derive(Clone, Copy)]
pub(super) struct Band {
    from: f32,
    to: f32,
}

impl Band {
    /// Whether a row with its top at `y` is in the band.
    pub(super) fn holds(&self, y: f32) -> bool {
        y + SIDEBAR_ROW_H > self.from && y < self.to
    }
}

/// The room `rows` rows that are not built take.
pub(super) fn gap(key: String, rows: usize) -> El {
    el().key(key)
        .w_full()
        .h(rows as f32 * SIDEBAR_ROW_H)
        .transition(Transition::none())
}

/// The height of the top items and the rule under them.
pub(super) fn top_height(v: &ViewState) -> f32 {
    match v.top_items.len() {
        0 => 0.0,
        n => n as f32 * SIDEBAR_ROW_H + SIDEBAR_RULE_GAP_ABOVE + SIDEBAR_RULE_GAP_BELOW + HAIRLINE,
    }
}

impl State {
    /// The conversations of `v` near what shows, with the rows `drawn` there.
    pub(super) fn rows_near<'a>(
        &self,
        v: &'a ViewState,
        drawn: impl Fn(&ChannelRow) -> bool,
    ) -> HashSet<&'a str> {
        let [from, to] = self.sidebar_window.built.get();
        let band = Band { from, to };
        let mut near = HashSet::new();
        let mut y = top_height(v);
        for sec in &v.sections {
            y += SECTION_HEADER_GAP + SECTION_HEADER_H;
            for r in sec.rows.iter().filter(|r| drawn(r)) {
                if band.holds(y) {
                    near.insert(r.id.as_str());
                }
                y += SIDEBAR_ROW_H;
            }
            if sec.kind == SectionKind::Channels && !sec.collapsed {
                y += SIDEBAR_ROW_H;
            }
        }
        near
    }

    pub(super) fn sidebar_scrolled(&mut self, at: ScrollPos, tx: &mut Tx) {
        let w = &mut self.sidebar_window;
        (w.offset, w.viewport) = (at.offset[1], Some(at.viewport[1]));
        // Rebuilt only when what shows gets within half the overscan of an end of what is built.
        let margin = w.overscan() / 2.0;
        let [from, to] = w.built.get();
        let above = from <= 0.0 || w.offset - margin >= from;
        if above && w.offset + w.height() + margin <= to {
            tx.live_only();
        }
    }

    pub(super) fn sidebar_row_focused(&mut self, id: &str, focused: bool, tx: &mut Tx) {
        if focused && self.sidebar_window.focus.as_deref() != Some(id) {
            self.sidebar_window.focus = Some(id.to_string());
        } else {
            tx.live_only();
        }
    }

    /// Typing goes to the next item that starts with it, built or not.
    pub(super) fn sidebar_typed(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let text = match &ev.key {
            Key::Text(t) if !(t.trim().is_empty() || ev.mods.alt || ev.mods.ctrl) => t,
            _ => {
                self.sidebar_window.typed.reset();
                return false;
            }
        };
        let (keys, labels): (Vec<String>, Vec<String>) = items(self).into_iter().unzip();
        let from = tx
            .focused()
            .and_then(|at| keys.iter().position(|k| k == at));
        let now = tx.clock();
        let Some(to) = self.sidebar_window.typed.typed(text, now, from, &labels) else {
            return false;
        };
        self.sidebar_window.focus = Some(keys[to].clone());
        tx.focus(keys[to].clone(), true);
        true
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

/// Where the next row starts: with the rows on the move left out, and with them whole.
pub(super) struct Cursor {
    pub(super) without: f32,
    pub(super) with: f32,
    pub(super) band: Band,
}

impl Cursor {
    fn pass(&mut self, height: f32) {
        self.without += height;
        self.with += height;
    }
}

/// A row's place in its section.
#[derive(Clone, Copy)]
struct Place<'a> {
    row: &'a ChannelRow,
    drawn: bool,
    moving: bool,
    /// The row left the list and folds away.
    gone: bool,
}

impl Place<'_> {
    /// In the list to stay: the keyboard reaches it and a screen reader counts it.
    fn stays(&self) -> bool {
        self.drawn && !self.gone
    }
}

/// The section's rows that are drawn or on the move, in order. `section` as drawn.
fn places<'a>(s: &'a State, section: &str, sec: &'a SidebarSection) -> Vec<Place<'a>> {
    let folding = !s.folding.is_empty();
    let place = |r: &'a ChannelRow, drawn: bool, gone: bool| {
        let moving = folding && s.fold_moving(&row_fold(section, &r.id));
        (drawn || moving).then_some(Place {
            row: r,
            drawn,
            moving,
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
    at.pass(SECTION_HEADER_GAP + SECTION_HEADER_H);
    let places = places(s, id, sec);
    let kept = kept(s, &places, selected);
    let count = places.iter().filter(|p| p.stays()).count();
    let (mut out, mut skipped, mut position) = (Vec::new(), 0, 0);
    for (i, p) in places.iter().enumerate() {
        position += usize::from(p.stays());
        let shown = at.band.holds(at.with) || (!p.moving && at.band.holds(at.without));
        let open = if p.moving {
            p.drawn != s.fold_waits(&row_fold(id, &p.row.id))
        } else {
            true
        };
        at.with += SIDEBAR_ROW_H;
        if !p.moving {
            at.without += SIDEBAR_ROW_H;
        }
        if !shown && !kept.contains(&i) {
            skipped += usize::from(open);
            continue;
        }
        if skipped > 0 {
            out.push(gap(format!("gap-{id}-{}", p.row.id), skipped));
            skipped = 0;
        }
        let selected = !p.gone && selected == Some(p.row.id.as_str());
        let row = sidebar_row(s, id, p.row, p.drawn, selected, position, count, t);
        out.push(if p.gone { row.inert() } else { row });
    }
    if skipped > 0 {
        out.push(gap(format!("gap-{id}-end"), skipped));
    }
    // Slack ends the Channels section with its "Add channels" row, which folds too.
    if sec.kind == SectionKind::Channels && (!sec.collapsed || s.fold_moving(id)) {
        at.pass(SIDEBAR_ROW_H);
        out.push(super::switcher::fold(
            format!("fold-{id}-add"),
            sec.collapsed == s.fold_waits(id),
            add_channels_row(s, t),
        ));
    }
    out
}

/// Row `r`, the `position`th of `count`, in its fold. `section` as drawn.
#[allow(clippy::too_many_arguments)]
fn sidebar_row(
    s: &State,
    section: &str,
    r: &ChannelRow,
    drawn: bool,
    selected: bool,
    position: usize,
    count: usize,
    t: &Theme,
) -> El {
    let fold = row_fold(section, &r.id);
    let id = r.id.clone();
    let mut row = channel_row(s, r, selected, t)
        .on_focus_change(move |s: &mut State, f, tx| s.sidebar_row_focused(&id, f, tx));
    if drawn {
        row = row.position_in_set(position, count);
    }
    super::switcher::fold(
        format!("fold-row-{section}-{}", r.id),
        drawn != s.fold_waits(&fold),
        arrange_drag::row_source(s, r, row),
    )
}

/// Every item of the list as `(key, what it reads as)`, in order, built or not.
pub(super) fn items(s: &State) -> Vec<(String, String)> {
    let v = s.view_state();
    let mut out: Vec<(String, String)> = (v.top_items.iter())
        .map(|i| (format!("top-{}", top_look(i.kind).0), i.title.clone()))
        .collect();
    for (sec, there) in shown_sections(s) {
        if !there {
            continue;
        }
        if sec.kind != SectionKind::Vip {
            out.push((format!("section-header-{}", sec.id), sec.title.clone()));
        }
        let places = places(s, s.drawn_as(&sec.id), sec);
        out.extend(places.iter().filter(|p| p.stays()).map(|p| {
            let recording = s.recording_unsent(&composer_key(&p.row.id, None));
            (p.row.id.clone(), p.row.spoken_label(recording))
        }));
        if sec.kind == SectionKind::Channels && !sec.collapsed {
            out.push((ADD_CHANNELS_KEY.to_string(), "Add channels".to_string()));
        }
    }
    out
}
