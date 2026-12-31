//! Where the toolbar of a message row goes: what of rows, lists and the pills over them layout
//! last reported, the toolbar's place by it (`slack_core`, `toolbar_place`) and which rows build
//! one at all.

use super::{Pane, Slot, State, day_chip, messages, right_click, theme::*, thread};
use rune::{El, Tx, el};
use slack_core::{Block, MessageLayout, MessageRow, VSpan};

const BAR_HEIGHT: f32 = TOOLBAR_BUTTON + 2.0 * TOOLBAR_PAD;

/// Where the rows that build a toolbar, the two message lists and their stuck day chips are on
/// screen, as their layout last reported. A row reports while its toolbar is placed by it
/// ([`State::toolbar_follows`]), so no reading here goes stale while it is used.
#[derive(Default)]
pub(super) struct Room {
    rows: Vec<(Pane, String, Block)>,
    /// The channel's list, then the thread's. The cards' are never reported.
    lists: [Option<Block>; 3],
    /// The pill last seen at the top of each list.
    chips: [Option<Block>; 3],
    /// The latest pill over the end of each list, while it shows.
    latest: [Option<Block>; 3],
}

impl Room {
    fn row(&self, pane: Pane, ts: &str) -> Option<Block> {
        let mut rows = self.rows.iter();
        rows.find(|(p, t, _)| *p == pane && t == ts).map(|r| r.2)
    }
}

fn span(r: [f32; 4]) -> VSpan {
    VSpan {
        top: r[1],
        bottom: r[1] + r[3],
    }
}

fn block(r: [f32; 4]) -> Block {
    Block {
        x: [r[0], r[0] + r[2]],
        y: span(r),
    }
}

/// How far above its row's top the toolbar sits, negative for below it, or `None` for a compact
/// row that is out of sight. Where it would lie over the stuck day chip, or the next day's on
/// its way up, it drops below it. Beside an edited row it stays off the edit box.
pub(super) fn toolbar_top(s: &State, m: &MessageRow, pane: Pane) -> Option<f32> {
    chip_top(s, m, pane).map(|top| off_latest(s, &m.ts, pane, off_edit(s, &m.ts, pane, top)))
}

/// `rise` of the toolbar of row `ts`, moved off the latest pill.
fn off_latest(s: &State, ts: &str, pane: Pane, rise: f32) -> f32 {
    let room = &s.conv_ui(pane).toolbar_room;
    let pill = s.latest_block(pane);
    let known = pill.zip(room.row(pane, ts));
    let Some(((pill, row), list)) = known.zip(room.lists[pane.slot.at()]) else {
        return rise;
    };
    let bar = bar_x(s, pane, row.x[1]);
    // Under the edit box it rises off the pill no higher than the box's bottom.
    let under = s.edited_row(pane).map(|e| e.y.bottom);
    let ceiling = list.y.top + s.list_cover(pane);
    let ceiling = under
        .filter(|&b| b <= row.y.top + 0.5)
        .map_or(ceiling, |b| ceiling.max(b));
    slack_core::clear_of_pill(rise, row.y, bar, BAR_HEIGHT, pill, ceiling)
}

/// `rise` of the toolbar of row `ts`, moved off the edit box of the row above or below it.
pub(super) fn off_edit(s: &State, ts: &str, pane: Pane, rise: f32) -> f32 {
    let row = s.conv_ui(pane).toolbar_room.row(pane, ts);
    let Some((row, edit)) = row.zip(s.edited_row(pane)) else {
        return rise;
    };
    slack_core::rise_off_edit(rise, row.y, edit.y, BAR_HEIGHT, EDIT_BAND_PAD)
}

/// [`layout_top`], cleared of the day chips.
fn chip_top(s: &State, m: &MessageRow, pane: Pane) -> Option<f32> {
    let top = layout_top(s, m, pane)?;
    if !s.may_meet_chip(pane) {
        return Some(top);
    }
    let room = &s.conv_ui(pane).toolbar_room;
    let list = room.lists[pane.slot.at()];
    let known = room.row(pane, &m.ts).zip(room.chips[pane.slot.at()]);
    let Some(((row, chip), list)) = known.zip(list) else {
        return Some(top);
    };
    let ceiling = list.y.top + s.list_cover(pane);
    // What is out of sight above the list, or under the unread bar, is cleared as a chip is.
    let above = Block {
        x: list.x,
        y: VSpan {
            top: f32::MIN,
            bottom: ceiling,
        },
    };
    let mut chips = vec![above, chip];
    if s.ends_day(pane, &m.ts) {
        // Its width is not known before it shows: as wide as any.
        let mid = (row.x[0] + row.x[1]) / 2.0;
        chips.push(Block {
            x: [
                mid - day_chip::MAX_PILL_W / 2.0,
                mid + day_chip::MAX_PILL_W / 2.0,
            ],
            y: slack_core::next_day_chip(
                row.y,
                day_chip::PILL_INSET,
                ceiling + day_chip::STUCK_PILL_TOP,
                day_chip::CLEAR_OF_CHIP - day_chip::STUCK_PILL_TOP,
            ),
        });
    }
    Some(slack_core::clear_of_chip(
        top,
        row.y,
        bar_x(s, pane, row.x[1]),
        BAR_HEIGHT,
        &chips,
        ceiling,
        s.list_floor(pane).unwrap_or(f32::MAX),
    ))
}

/// Whether the toolbar at `top` left its row upwards, over the rows above.
pub(super) fn rose_off(top: f32) -> bool {
    slack_core::bridge_above(top, BAR_HEIGHT).is_some()
}

/// The strip under or over a row whose toolbar moved away from it: the row's, so that the
/// pointer gets across to the toolbar.
pub(super) fn bridge(s: &State, m: &MessageRow, pane: Pane) -> Option<El> {
    let (rise, row) = (
        toolbar_top(s, m, pane)?,
        s.conv_ui(pane).toolbar_room.row(pane, &m.ts)?,
    );
    let [left, right] = bar_x(s, pane, row.x[1]);
    // From where, and how far down.
    let (from, gap) = match slack_core::bridge_above(rise, BAR_HEIGHT) {
        Some(gap) => (-gap, gap),
        None => (
            row.y.bottom - row.y.top - COMPACT_FOLLOW_PAD_Y,
            slack_core::bridge(rise, row.y, COMPACT_FOLLOW_PAD_Y)?,
        ),
    };
    Some(
        el().key(format!("{}bridge-{}", pane.prefix(), m.ts))
            .size(right - left, gap)
            .pin(None, Some(from), Some(TOOLBAR_RIGHT), None)
            .on_hover_change_any(|_, tx: &mut Tx| tx.live_only()),
    )
}

/// The left and right edge of the toolbar of a row that ends at `row_right`.
fn bar_x(s: &State, pane: Pane, row_right: f32) -> [f32; 2] {
    // Its buttons: the quick reactions, React, Forward, Save, More, and Reply in the channel.
    let buttons = s.view_state().quick_reactions.len() + 4 + usize::from(pane.is_channel());
    let right = row_right - TOOLBAR_RIGHT;
    let width = buttons as f32 * TOOLBAR_BUTTON + 2.0 * TOOLBAR_PAD;
    [right - width, right]
}

/// Where the message layout puts the toolbar, the day chip aside.
fn layout_top(s: &State, m: &MessageRow, pane: Pane) -> Option<f32> {
    if s.settings.layout == MessageLayout::Clean {
        // A continuation row has no header line to overlap, so the group sits higher.
        return Some(if m.show_header {
            TOOLBAR_TOP
        } else {
            TOOLBAR_TOP_CONTINUATION
        });
    }
    let list = s.conv_ui(pane).toolbar_room.lists[pane.slot.at()];
    let row = s.conv_ui(pane).toolbar_room.row(pane, &m.ts);
    let Some((row, list)) = row.zip(list) else {
        return Some(TOOLBAR_RISE);
    };
    // The unread bar lies over the channel list's top, the message box over a list's bottom.
    let area = VSpan {
        top: list.y.top + s.list_cover(pane),
        bottom: list.y.bottom - COMPOSER_OVERLAP,
    };
    slack_core::toolbar_rise(row.y, area, BAR_HEIGHT, TOOLBAR_RISE, COMPACT_FOLLOW_PAD_Y)
}

impl State {
    /// How much of the top of the list of `pane` the unread bar lies over.
    fn list_cover(&self, pane: Pane) -> f32 {
        match pane.slot {
            Slot::Channel => self.unread_bar_cover(pane),
            Slot::Thread | Slot::Card(_) => 0.0,
        }
    }

    /// Whether `pane` is so narrow that a toolbar and the stuck day chip can overlap across. A
    /// row spans its list.
    fn may_meet_chip(&self, pane: Pane) -> bool {
        let room = &self.conv_ui(pane).toolbar_room;
        room.lists[pane.slot.at()].is_some_and(|l| {
            slack_core::may_meet_chip(bar_x(self, pane, l.x[1]), l.x, day_chip::MAX_PILL_W)
        })
    }

    /// The message of `pane` with an open edit box.
    pub(super) fn editing_in(&self, pane: Pane) -> Option<&str> {
        let edit = self.editing.as_ref().filter(|e| e.pane == pane);
        edit.map(|e| e.ts.as_str())
    }

    /// Where the row of that message is, once it reported.
    fn edited_row(&self, pane: Pane) -> Option<Block> {
        let room = &self.conv_ui(pane).toolbar_room;
        room.row(pane, self.editing_in(pane)?)
    }

    /// Whether the row of message `ts` reports where it is: it builds a toolbar, or other
    /// toolbars keep off its edit box.
    pub(super) fn places_toolbars(&self, pane: Pane, ts: &str) -> bool {
        self.has_toolbar(pane, ts) || self.editing_in(pane) == Some(ts)
    }

    /// Whether the toolbar of a row of `pane` is placed by where the row is, which the row then
    /// reports. An open edit box places them all. A row that reports runs the view once as scrolling unmounts it, so in a wide
    /// pane of the clean layout none does.
    pub(super) fn toolbar_follows(&self, pane: Pane) -> bool {
        // A card's toolbar sits where its row does: its title is room enough above.
        self.editing_in(pane).is_some()
            || !pane.is_card()
                && (self.settings.layout != MessageLayout::Clean
                    || self.may_meet_chip(pane)
                    || self.may_meet_latest(pane))
    }

    /// Where the latest pill of `pane` lies, while it shows.
    fn latest_block(&self, pane: Pane) -> Option<Block> {
        let room = &self.conv_ui(pane).toolbar_room;
        room.latest[pane.slot.at()].filter(|_| self.latest_pill(pane).is_some())
    }

    /// Whether `pane` is so narrow that a toolbar and the latest pill can overlap across.
    fn may_meet_latest(&self, pane: Pane) -> bool {
        let list = self.conv_ui(pane).toolbar_room.lists[pane.slot.at()];
        list.zip(self.latest_block(pane)).is_some_and(|(l, p)| {
            let width = p.x[1] - p.x[0];
            slack_core::may_meet_chip(bar_x(self, pane, l.x[1]), l.x, width)
        })
    }

    /// The pointer came onto a row, which now builds its toolbar. The toolbar is placed by where
    /// the row is, read here for the first frame and then told by the row.
    pub(super) fn hover_row(&mut self, pane: Pane, ts: String, tx: &mut Tx) {
        if self
            .conv_ui(pane)
            .hover_msg
            .as_ref()
            .is_some_and(|(p, t)| (*p, t) == (pane, &ts))
        {
            return;
        }
        let list = match pane.slot {
            Slot::Channel => messages::LIST_KEY.to_string(),
            Slot::Thread => self
                .thread_shown(pane)
                .map(|t| thread::list_key(&t.root_ts))
                .unwrap_or_default(),
            Slot::Card(_) => String::new(),
        };
        let line = right_click::line_key(pane, &ts);
        let edited = self.editing_in(pane).map(str::to_string);
        tx.read_elements(move |s: &mut State, elements, _| {
            let find = |key: &str| {
                elements
                    .iter()
                    .find(|e| !e.exiting && e.key.as_deref() == Some(key))
                    .map(|e| e.rect)
            };
            s.take_hover(pane, ts.clone());
            if let Some(list) = find(&list) {
                s.list_moved(pane, list);
            }
            if let Some(edited) = &edited {
                let shown = find(&right_click::line_key(pane, edited));
                let rows = &mut s.conv_ui_mut(pane).toolbar_room.rows;
                rows.retain(|(p, t, _)| *p != pane || t != edited);
                if let Some(row) = shown {
                    s.put_row(pane, edited, block(row));
                }
            }
            if let Some(row) = find(&line) {
                s.put_row(pane, &ts, block(row));
            }
        });
    }

    fn take_hover(&mut self, pane: Pane, ts: String) {
        let ui = self.conv_ui_mut(pane);
        ui.hover_prev = ui.hover_msg.replace((pane, ts));
    }

    /// Whether the row of message `ts` builds its toolbar: hovered now or just before, focused,
    /// or with its menu or picker open. Every row building a hidden one costs about 40% of a
    /// scroll frame.
    pub(super) fn has_toolbar(&self, pane: Pane, ts: &str) -> bool {
        let ui = self.conv_ui(pane);
        let hovered = [&ui.hover_msg, &ui.hover_prev]
            .into_iter()
            .flatten()
            .any(|(p, t)| *p == pane && t == ts);
        hovered
            || self.is_message_focused(pane, ts)
            || self.menu_is_for(pane, ts)
            || self.picker.as_ref().is_some_and(|p| p.is_for(pane, ts))
    }

    fn put_row(&mut self, pane: Pane, ts: &str, row: Block) {
        let mut rows = std::mem::take(&mut self.conv_ui_mut(pane).toolbar_room.rows);
        rows.retain(|(p, t, _)| (*p, t.as_str()) != (pane, ts) && self.places_toolbars(*p, t));
        rows.push((pane, ts.to_string(), row));
        self.conv_ui_mut(pane).toolbar_room.rows = rows;
    }

    /// The row of message `ts`, one that places toolbars, is at `rect`: a scroll, a new message
    /// or a resize moved it. The view runs again only when that moves a toolbar.
    pub(super) fn row_moved(&mut self, pane: Pane, ts: &str, rect: [f32; 4], tx: &mut Tx) {
        if !self.places_toolbars(pane, ts) {
            return tx.live_only();
        }
        let edited = self.editing_in(pane) == Some(ts);
        let places = |s: &State| match edited {
            true => s.toolbar_places(pane),
            false => vec![s.toolbar_place_of(pane, ts)],
        };
        let before = places(self);
        self.put_row(pane, ts, block(rect));
        if places(self) == before {
            tx.live_only();
        }
    }

    /// The message list of `pane` is at `rect`.
    pub(super) fn list_moved(&mut self, pane: Pane, rect: [f32; 4]) {
        self.conv_ui_mut(pane).toolbar_room.lists[pane.slot.at()] = Some(block(rect));
    }

    /// The latest pill of `pane` is at `rect`. The view runs again only when that moves a
    /// toolbar.
    pub(super) fn latest_moved(&mut self, pane: Pane, rect: [f32; 4], tx: &mut Tx) {
        let before = self.toolbar_places(pane);
        self.conv_ui_mut(pane).toolbar_room.latest[pane.slot.at()] = Some(block(rect));
        if self.toolbar_places(pane) == before {
            tx.live_only();
        }
    }

    /// How the toolbars of the rows of `pane` that report are drawn.
    fn toolbar_places(&self, pane: Pane) -> Vec<Option<(f32, f32)>> {
        let rows = self.conv_ui(pane).toolbar_room.rows.iter();
        rows.filter(|r| r.0 == pane)
            .map(|r| self.toolbar_place_of(pane, &r.1))
            .collect()
    }

    /// A day chip's pill of `pane` is at `rect`. Only one at the list's top, stuck or being
    /// pushed off it, is kept. The view runs again only when that moves a toolbar.
    pub(super) fn chip_moved(&mut self, pane: Pane, rect: [f32; 4], tx: &mut Tx) {
        let cover = self.list_cover(pane);
        let list = self.conv_ui(pane).toolbar_room.lists[pane.slot.at()];
        if list.is_none_or(|l| rect[1] > l.y.top + cover + day_chip::STUCK_PILL_TOP + 0.5) {
            return tx.live_only();
        }
        let before = self.toolbar_places(pane);
        self.conv_ui_mut(pane).toolbar_room.chips[pane.slot.at()] = Some(block(rect));
        if self.toolbar_places(pane) == before {
            tx.live_only();
        }
    }

    /// What of a row decides how its toolbar is drawn: its rise, and below the row also the
    /// row's height, for the strip in between.
    fn toolbar_place_of(&self, pane: Pane, ts: &str) -> Option<(f32, f32)> {
        let rise = self
            .message_in(pane, ts)
            .and_then(|m| toolbar_top(self, m, pane))?;
        let row = self.conv_ui(pane).toolbar_room.row(pane, ts);
        let height = row.filter(|_| rise < 0.0).map(|r| r.y.bottom - r.y.top);
        Some((rise, height.unwrap_or_default()))
    }

    fn ends_day(&self, pane: Pane, ts: &str) -> bool {
        self.pane_info(pane)
            .is_some_and(|p| slack_core::ends_day(p.rows, ts))
    }
}
