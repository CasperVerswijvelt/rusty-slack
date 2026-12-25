//! The keyboard in the Emoji tab: the arrows move the active cell, Enter picks it, and a
//! screen reader is told how many a search found.

use super::{GridRow, query};
use crate::ui::{
    State,
    announce::say_count,
    theme::{PICKER_COLUMNS, PICKER_LIMIT, PICKER_ROW_H},
};
use rune::{Key, KeyEvent, Mods, Tx};
use slack_core::{EmojiRef, GridAt, GridKey, ListNoun, grid_first, grid_step, search_emoji};

/// The active cell.
pub(super) struct Active {
    /// Its row among the grid's (the results' while searching) and the column asked for.
    at: GridAt,
    /// The column it is in.
    col: usize,
    pub(super) emoji: EmojiRef,
}

impl Active {
    pub(super) fn cell(&self) -> (usize, usize) {
        (self.at.row, self.col)
    }
}

impl State {
    /// An arrow key in the search field. Up and Down always move between cells; Left and Right
    /// only once one is active, else they move the caret. True when the key was taken.
    pub(super) fn picker_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        // Before the picker is borrowed: an `Arc`, so the clone is cheap.
        let custom = self.view.custom_emoji.clone();
        let Some(p) = self.picker.as_mut() else {
            return false;
        };
        let key = match ev.key {
            Key::Up => GridKey::Up,
            Key::Down => GridKey::Down,
            Key::Left if p.active.is_some() => GridKey::Left,
            Key::Right if p.active.is_some() => GridKey::Right,
            _ => return false,
        };
        if ev.mods != Mods::NONE {
            return false;
        }
        let q = query(&p.search.text);
        let searching = !q.is_empty();
        let found = match searching {
            true => search_emoji(q, PICKER_LIMIT, &custom),
            false => Vec::new(),
        };
        let cells: Vec<&[EmojiRef]> = match searching {
            true => found.chunks(PICKER_COLUMNS).collect(),
            false => p
                .rows
                .iter()
                .map(|r| match *r {
                    GridRow::Header(_) => &[][..],
                    GridRow::Cells(g, at) => {
                        let all = &p.groups[g].emoji;
                        &all[at..(at + PICKER_COLUMNS).min(all.len())]
                    }
                })
                .collect(),
        };
        let len = |i: usize| cells.get(i).map_or(0, |c| c.len());
        let at = match &p.active {
            Some(a) => Some(grid_step(cells.len(), len, a.at, key)),
            // The first one on show.
            None => {
                let from = match searching {
                    true => 0,
                    false => (p.scroll_y / PICKER_ROW_H - 0.01).ceil().max(0.0) as usize,
                };
                grid_first(cells.len(), len, from)
            }
        };
        let Some(at) = at else { return true };
        let col = at.in_row(len(at.row));
        let emoji = cells[at.row][col].clone();
        let row = match searching {
            true => format!("emoji-row-found-{}", at.row),
            false => {
                // Going up onto a section's first row brings its heading along.
                let up = matches!(key, GridKey::Up | GridKey::Left);
                let heading = at.row.checked_sub(1).map(|i| p.rows[i]);
                match heading {
                    Some(h @ GridRow::Header(_)) if up => h.key(),
                    _ => p.rows[at.row].key(),
                }
            }
        };
        p.active = Some(Active { at, col, emoji });
        p.active_last = true;
        tx.scroll_into_view(row);
        true
    }

    /// The search field changed: a new query has no active cell, and its count is said.
    pub(super) fn picker_searched(&mut self, tx: &mut Tx) {
        // Before the picker is borrowed: an `Arc`, so the clone is cheap.
        let custom = self.view.custom_emoji.clone();
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        let q = query(&p.search.text);
        if q == p.asked {
            return;
        }
        p.asked = q.to_string();
        p.active = None;
        p.scroll_y = 0.0;
        let found = (!q.is_empty()).then(|| search_emoji(q, PICKER_LIMIT, &custom).len());
        say_count(p.count.say(found, false, ListNoun::Suggestions), tx);
    }

    /// Enter in the search field: the active cell, else the first match.
    pub(super) fn picker_submit(&mut self) {
        let active = self.picker.as_ref().and_then(|p| p.active.as_ref());
        match active.map(|a| a.emoji.clone()) {
            Some(e) => self.pick_emoji(&e),
            None => self.pick_first(),
        }
    }
}
