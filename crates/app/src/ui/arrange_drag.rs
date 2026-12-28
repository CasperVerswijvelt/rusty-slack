//! Dragging: a conversation onto a section, and the items of a list into another order
//! ([`ListDrag`]: the sections, the workspace tiles, the rail tabs in Preferences, the bookmark
//! chips). Rune's payload drag does
//! the edge scroll, Escape, the window losing the focus and the click that no longer comes; here
//! is what may drop where, the mark that shows it, and the glide of a moved section.

use super::{State, motion::Motion, rail, sidebar, theme::*};
use rune::{
    Color, DragPayload, El, PayloadHover, PresentedOutcome, Transition, Tx, col, el, spacer,
};
use slack_core::arrange::{Side, moved};
use slack_core::{
    BookmarkCommand, ChannelRow, Command, SectionKind, SidebarSection, ViewState, drop_on,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// A conversation on the move.
#[derive(Clone, PartialEq)]
struct RowDrag {
    team: String,
    id: String,
}

/// An item of the [`ListDrag`] of that name on the move.
#[derive(Clone, PartialEq)]
struct ItemDrag {
    list: String,
    id: String,
}

/// What a release now would do.
#[derive(Clone, PartialEq)]
enum Mark {
    /// This section takes the row.
    Section(String),
    /// The item lands on that side of item `over`.
    Line {
        list: String,
        over: String,
        side: Side,
    },
}

#[derive(Default)]
pub(super) struct Arrange {
    dragging: Option<DragPayload>,
    mark: Option<Mark>,
    /// The sections asked to move whose new place core has not shown yet.
    asked: Vec<String>,
    /// The bookmark asked to move whose new place core has not shown yet.
    asked_chip: Option<String>,
    /// The moved section or chip while it and those it passes glide, and since when.
    glide: Option<(String, f64)>,
    /// The colours last drawn: a preview is built outside the view.
    theme: Cell<Option<Theme>>,
}

impl Arrange {
    /// Another workspace is on screen.
    pub(super) fn clear(&mut self) {
        let theme = self.theme.take();
        *self = Arrange::default();
        self.theme.set(theme);
    }

    pub(super) fn drawn_in(&self, t: &Theme) {
        self.theme.set(Some(*t));
    }

    pub(super) fn dragging(&self) -> bool {
        self.dragging.is_some()
    }

    /// Any way a section or a chip moves goes through a command: a drop, a menu, a key.
    pub(super) fn sent(&mut self, cmd: &Command) {
        match cmd {
            Command::MoveSection { section, .. } => self.asked.push(section.clone()),
            Command::Bookmark(BookmarkCommand::Move { id, .. }) => {
                self.asked_chip = Some(id.clone());
            }
            _ => {}
        }
    }

    /// The section or chip that glides now.
    pub(super) fn gliding(&self) -> Option<&str> {
        self.glide.as_ref().map(|(id, _)| id.as_str())
    }

    /// The conversation whose row is dragged.
    pub(super) fn dragged_row(&self) -> Option<&str> {
        let row = self.dragging.as_ref()?.downcast_ref::<RowDrag>()?;
        Some(&row.id)
    }

    fn drags<P: PartialEq + Send + Sync + 'static>(&self, what: &P) -> bool {
        (self.dragging.as_ref()).is_some_and(|d| d.downcast_ref::<P>() == Some(what))
    }
}

/// Which way a [`ListDrag`]'s items follow each other.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Axis {
    Vertical,
    Horizontal,
}

/// The items of a [`ListDrag`] as drawn.
type Order = Rc<dyn Fn(&State) -> Vec<String>>;
/// Moves an item of a [`ListDrag`].
type DropTo = Rc<dyn Fn(&mut State, String, String, Side)>;

/// A list whose items the user puts in order by dragging them. A line shows where the
/// item would land: before or after the hovered one, by its middle, and none where the order
/// would not change. The item is its own drop target, so [`ListDrag::target`] goes on its
/// outermost element and [`ListDrag::source`] on the part that is grabbed.
#[derive(Clone)]
pub(super) struct ListDrag {
    /// Names the list, with its workspace when it has one: it takes no item of another list.
    pub(super) name: String,
    pub(super) axis: Axis,
    /// The items as drawn, in order.
    pub(super) order: Order,
    /// The space before each item; the line goes in its middle. In a vertical list the item
    /// starts with it, in a horizontal one it lies between the items.
    pub(super) gap: f32,
    /// The line's colour: one that shows on what the list is drawn on.
    pub(super) color: fn(&Theme) -> Color,
    /// Puts the item on that side of the other: `(state, item, other, side)`.
    pub(super) drop: DropTo,
}

impl ListDrag {
    /// Makes `e` the handle of item `id`. A click on it still works.
    pub(super) fn source(
        &self,
        s: &State,
        e: El,
        id: &str,
        preview: impl Fn(&State, &Theme) -> Option<El> + 'static,
    ) -> El {
        source(s, e, self.item(id), preview)
    }

    /// Makes `e`, item `id` with all it holds, dim while dragged and take another item of the
    /// list, with the line over it.
    pub(super) fn target(&self, s: &State, e: El, id: &str, t: &Theme) -> El {
        let (accepts, hover, drop) = (self.clone(), self.clone(), self.clone());
        let (hover_id, drop_id) = (id.to_string(), id.to_string());
        dimmed(s, e, &self.item(id))
            .children(self.line(s, id, t))
            .accepts_payload(move |_: &State, p| accepts.takes(p))
            .on_payload_hover(move |s: &mut State, h, _: &mut Tx| {
                s.arrange.mark = hover.mark(s, h, &hover_id);
            })
            .on_payload_drop_as(move |s: &mut State, d: &ItemDrag, at, _: &mut Tx| {
                let at = drop.along((at.x, at.w), (at.y, at.h));
                drop.dropped(s, d, &drop_id, at);
            })
    }

    fn item(&self, id: &str) -> ItemDrag {
        ItemDrag {
            list: self.name.clone(),
            id: id.to_string(),
        }
    }

    fn takes(&self, p: &DragPayload) -> bool {
        (p.downcast_ref::<ItemDrag>()).is_some_and(|d| d.list == self.name)
    }

    /// Of the pointer's `(place, length)` across and down an item, the one along the list.
    fn along(&self, x: (f32, f32), y: (f32, f32)) -> (f32, f32) {
        match self.axis {
            Axis::Vertical => y,
            Axis::Horizontal => x,
        }
    }

    /// Which side of `over` the item lands on with the pointer at `at` of its length `len`.
    fn side(&self, s: &State, d: &ItemDrag, over: &str, (at, len): (f32, f32)) -> Option<Side> {
        let side = if at < len / 2.0 {
            Side::Before
        } else {
            Side::After
        };
        let order = (self.order)(s);
        let over = over.to_string();
        (d.list == self.name && moved(&order, &d.id, &over, side) != order).then_some(side)
    }

    fn mark(&self, s: &State, h: &PayloadHover, over: &str) -> Option<Mark> {
        let at = h.point()?;
        let along = self.along((at.x, at.w), (at.y, at.h));
        let side = self.side(s, h.downcast_ref()?, over, along)?;
        Some(Mark::Line {
            list: self.name.clone(),
            over: over.to_string(),
            side,
        })
    }

    fn dropped(&self, s: &mut State, d: &ItemDrag, over: &str, at: (f32, f32)) {
        if let Some(side) = self.side(s, d, over, at) {
            (self.drop)(s, d.id.clone(), over.to_string(), side);
        }
    }

    fn line(&self, s: &State, id: &str, t: &Theme) -> Option<El> {
        let Some(Mark::Line { list, over, side }) = &s.arrange.mark else {
            return None;
        };
        if *list != self.name || over != id {
            return None;
        }
        let half = DROP_LINE / 2.0;
        if self.axis == Axis::Horizontal {
            let out = Some(-(self.gap / 2.0 + half));
            let (left, right) = match side {
                Side::Before => (out, None),
                Side::After => (None, out),
            };
            let line = el().key("drop-line").w(DROP_LINE).radius(half);
            let line = line.fill((self.color)(t)).inert();
            let line = line.transition(Transition::none());
            return Some(line.pin(left, Some(0.0), right, Some(0.0)));
        }
        // Below the last item nothing follows: the line stays inside it.
        let last = (self.order)(s).last().is_some_and(|l| l == id);
        let y = match side {
            Side::Before => self.gap / 2.0 - half,
            Side::After if last => 0.0,
            Side::After => self.gap / 2.0 + half,
        };
        let line = (col().key("drop-line").w_full().h(DROP_LINE))
            .radius(half)
            .fill((self.color)(t));
        // Where its place is scrolled out it stays just inside the edge of what shows.
        let over = overlay(y);
        Some(match side {
            Side::Before => over.child(line.sticky_top(DROP_LINE)),
            Side::After => over.child(spacer()).child(line.sticky_bottom(DROP_LINE)),
        })
    }
}

/// A layer over a whole item, `y` lower than it. It shows and goes at once, as the pointer moves.
fn overlay(y: f32) -> El {
    col()
        .absolute(0.0, y)
        .w_full()
        .h_full()
        .inert()
        .transition(Transition::none())
}

/// `e` starts a drag of `what`. While anything is dragged it shows no hover: the marks alone
/// say where the drop goes.
fn source<P: PartialEq + Clone + Send + Sync + 'static>(
    s: &State,
    e: El,
    what: P,
    preview: impl Fn(&State, &Theme) -> Option<El> + 'static,
) -> El {
    let e = if s.arrange.dragging() {
        e.hover(Color::TRANSPARENT)
    } else {
        e
    };
    e.drag_payload(what)
        .drag_preview(move |s: &State| {
            let t = s.arrange.theme.get();
            t.and_then(|t| preview(s, &t)).unwrap_or_else(col)
        })
        .on_payload_drag_start(|s: &mut State, p, _: &mut Tx| {
            s.arrange.dragging = Some(p.clone());
            s.arrange.mark = None;
        })
        // It comes once for every start, also when the source is gone by then.
        .on_payload_drag_end(|s: &mut State, _, tx: &mut Tx| {
            s.arrange.dragging = None;
            s.arrange.mark = None;
            s.release_hold(tx);
        })
}

/// `e` is dim while `what` is dragged from it.
fn dimmed<P: PartialEq + Send + Sync + 'static>(s: &State, e: El, what: &P) -> El {
    let e = e.opacity_motion(Motion::fade(Motion::SHORT, Duration::ZERO));
    if s.arrange.drags(what) {
        e.opacity(DRAG_SOURCE_OPACITY)
    } else {
        e.opacity(1.0)
    }
}

/// A preview: `e` on the sidebar's own surface, with an edge to tell the two apart.
fn on_sidebar(e: El, t: &Theme) -> El {
    col()
        .w_full()
        .fill(t.sidebar_bg)
        .radius(SIDEBAR_ROW_RADIUS)
        .border(1.0, t.hover_sidebar)
        .child(e)
}

fn find_row<'a>(v: &'a ViewState, id: &str) -> Option<(&'a SidebarSection, &'a ChannelRow)> {
    (v.sections.iter()).find_map(|s| Some((s, s.rows.iter().find(|r| r.id == id)?)))
}

/// What dropping the row on section `to` sends, `None` when that section does not take it.
fn row_drop(v: &ViewState, d: &RowDrag, to: &str) -> Option<Command> {
    if d.team != v.team_id || !v.sections_editable {
        return None;
    }
    let (from, row) = find_row(v, &d.id)?;
    let to = v.sections.iter().find(|s| s.id == to)?;
    Some(drop_on(row, from, to)?.command(vec![d.id.clone()]))
}

/// The sidebar row `e` of conversation `r`, dragged onto a section.
pub(super) fn row_source(s: &State, r: &ChannelRow, e: El) -> El {
    let v = s.view_state();
    if !v.sections_editable {
        return e;
    }
    let what = RowDrag {
        team: v.team_id.clone(),
        id: r.id.clone(),
    };
    let e = dimmed(s, e, &what);
    let id = r.id.clone();
    source(s, e, what, move |s, t| {
        let (_, r) = find_row(s.view_state(), &id)?;
        let selected = s.selected_row() == Some(id.as_str());
        Some(on_sidebar(sidebar::channel_row(s, r, selected, t), t))
    })
}

fn sections(s: &State) -> ListDrag {
    ListDrag {
        axis: Axis::Vertical,
        name: format!("sections-{}", s.view_state().team_id),
        order: Rc::new(|s| {
            let sections = s.view_state().sections.iter();
            let movable = sections.filter(|s| s.kind != SectionKind::Vip);
            movable.map(|s| s.id.clone()).collect()
        }),
        gap: SECTION_HEADER_GAP,
        color: |t| t.accent_blue,
        drop: Rc::new(|s, section, anchor, side| {
            s.command(Command::MoveSection {
                section,
                anchor,
                side,
            })
        }),
    }
}

fn workspaces() -> ListDrag {
    ListDrag {
        axis: Axis::Vertical,
        name: "workspaces".to_string(),
        order: Rc::new(|s| s.team_ids()),
        gap: rail::TILE_GAP,
        color: |t| t.frame_text,
        drop: Rc::new(|s, team, anchor, side| s.move_workspace(&team, &anchor, side)),
    }
}

/// Workspace `team`'s tile `e` in its place on the rail, dragged to another one when there is
/// more than one.
pub(super) fn workspace_item(s: &State, team: &str, e: El, t: &Theme) -> El {
    if s.workspace_count() < 2 {
        return rail::tile_place(team, e);
    }
    let list = workspaces();
    let id = team.to_string();
    let e = list.source(s, e, team, move |s, t| {
        let i = s.team_ids().iter().position(|team| *team == id)?;
        let tile = s.tiles().into_iter().nth(i)?;
        Some(on_rail(rail::workspace_tile(&tile, i == s.active, t), t))
    });
    list.target(s, rail::tile_place(team, e), team, t)
}

/// A preview of a tile: on the rail's own colour, which shows around it. The root is the tile's
/// size, so it stays under the pointer where it was taken; its ring and badge reach beyond.
fn on_rail(tile: El, t: &Theme) -> El {
    let out = RAIL_BADGE_OUT + RAIL_RING_GAP;
    let back = el()
        .absolute(-out, -out)
        .w(RAIL_TILE_W + 2.0 * out)
        .h(RAIL_TILE_H + 2.0 * out)
        .radius(RAIL_RING_RADIUS)
        .fill(t.frame);
    col().w(RAIL_TILE_W).h(RAIL_TILE_H).child(back).child(tile)
}

/// The section header `e`, dragged to another place among the sections.
pub(super) fn header_source(s: &State, sec: &SidebarSection, e: El) -> El {
    if sec.kind == SectionKind::Vip {
        return e;
    }
    let id = sec.id.clone();
    sections(s).source(s, e, &sec.id, move |s, t| {
        let mut sections = s.view_state().sections.iter();
        let sec = sections.find(|s| s.id == id)?;
        let header = sidebar::section_header(s, sec, t).mt(0.0);
        Some(on_sidebar(header, t))
    })
}

/// Section `id` with all it holds: it takes a row or another section, and glides with the
/// sections when one of them moves. One that is folding away only glides.
pub(super) fn section_item(s: &State, id: &str, there: bool, content: El, t: &Theme) -> El {
    let key = format!("{}-{}", s.view_state().team_id, s.drawn_as(id));
    let item = col()
        .key(format!("place-section-{key}"))
        .w_full()
        .child(content);
    // What is not for the list (a row) goes on to the element around it.
    let mut list = s.view_state().sections.iter();
    let fixed = list.any(|sec| sec.id == id && sec.kind == SectionKind::Vip);
    let item = if there && !fixed {
        sections(s).target(s, item, id, t)
    } else {
        item
    };
    let mut e = col().key(format!("glide-section-{key}")).w_full();
    if let Some((moved, _)) = &s.arrange.glide {
        e = e.frame_motion(Motion::size(Motion::MEDIUM));
        if moved == id {
            // Over the ones it passes, which must not show through.
            e = e.raise().fill(t.sidebar_bg);
        }
    }
    let e = e.child(item);
    if there { takes_rows(s, e, id, t) } else { e }
}

/// `e`, section `id`, takes a dragged conversation and is marked under it.
fn takes_rows(s: &State, e: El, id: &str, t: &Theme) -> El {
    let mark = Mark::Section(id.to_string());
    let marked = s.arrange.mark.as_ref() == Some(&mark);
    let [accept_id, drop_id] = [(); 2].map(|()| id.to_string());
    e.children(marked.then(|| takes_row(t)))
        .accepts_payload(move |s: &State, p| {
            (p.downcast_ref()).is_some_and(|d| row_drop(s.view_state(), d, &accept_id).is_some())
        })
        .on_payload_hover(move |s: &mut State, h, _: &mut Tx| {
            s.arrange.mark = (!h.left()).then(|| mark.clone());
        })
        .on_payload_drop_as(move |s: &mut State, d: &RowDrag, _, _: &mut Tx| {
            if let Some(cmd) = row_drop(s.view_state(), d, &drop_id) {
                s.command(cmd);
            }
        })
}

/// The mark of the section that takes the dragged row: its outline, its header filled.
fn takes_row(t: &Theme) -> El {
    let outline = col()
        .key("drop-section")
        .w_full()
        .grow(1.0)
        .radius(SIDEBAR_ROW_RADIUS)
        .fill(Color::TRANSPARENT)
        .border(DROP_LINE, t.accent_blue)
        .child(
            col()
                .w_full()
                .h(SECTION_HEADER_H)
                .radius(SIDEBAR_ROW_RADIUS)
                .fill(t.hover_sidebar),
        );
    overlay(0.0).pt(SECTION_HEADER_GAP).child(outline)
}

impl State {
    /// Whether the view just taken shows a section the user moved in its new place: it and those
    /// it passes then glide there in this commit. Not together with a fold that must mount, whose
    /// commit lands at once.
    pub(super) fn section_glides(&mut self, before: &ViewState, tx: &mut Tx) -> bool {
        if self.arrange.asked.is_empty() || before.team_id != self.view.team_id {
            return false;
        }
        let ids = |v: &ViewState, other: &ViewState| -> Vec<String> {
            let there = |id: &str| other.sections.iter().any(|s| s.id == id);
            let ids = v.sections.iter().map(|s| s.id.clone());
            ids.filter(|id| there(id)).collect()
        };
        let (was, now) = (ids(before, &self.view), ids(&self.view, before));
        if was == now {
            return false;
        }
        let without = |order: &[String], id: &String| -> Vec<String> {
            order.iter().filter(|o| *o != id).cloned().collect()
        };
        let asked = &mut self.arrange.asked;
        let Some(i) = (asked.iter()).position(|id| without(&was, id) == without(&now, id)) else {
            asked.clear();
            return false;
        };
        let moved = asked.drain(..=i).next_back();
        if Motion::reduced() || self.folding.values().any(Option::is_none) {
            return false;
        }
        self.arrange.glide = moved.map(|id| (id, tx.clock()));
        glide_ends(tx);
        true
    }
}

impl State {
    /// Whether the view just taken shows a chip the user moved in its new place: the chips then
    /// glide there in this commit.
    pub(super) fn chip_glides(&mut self, before: &ViewState, tx: &mut Tx) -> bool {
        let Some(moved) = self.arrange.asked_chip.clone() else {
            return false;
        };
        if before.team_id != self.view.team_id || before.selected != self.view.selected {
            self.arrange.asked_chip = None;
            return false;
        }
        let ids =
            |v: &ViewState| -> Vec<String> { v.bookmarks.iter().map(|b| b.id.clone()).collect() };
        let now = ids(&self.view);
        if ids(before) == now || !now.contains(&moved) {
            return false;
        }
        self.arrange.asked_chip = None;
        if Motion::reduced() {
            return false;
        }
        self.arrange.glide = Some((moved, tx.clock()));
        glide_ends(tx);
        true
    }
}

/// Lets go of the glide once `MEDIUM` has passed, or at once when nothing is shown any more.
fn glide_ends(tx: &mut Tx) {
    tx.after_presented(|s: &mut State, outcome, tx: &mut Tx| {
        let Some((_, since)) = s.arrange.glide else {
            return;
        };
        let over = tx.clock() - since >= Motion::move_of(Motion::MEDIUM).as_secs_f64();
        if over || matches!(outcome, PresentedOutcome::Discarded) {
            s.arrange.glide = None;
            tx.instant();
        } else {
            glide_ends(tx);
        }
    });
}
