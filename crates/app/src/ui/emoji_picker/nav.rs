//! The keyboard in the Emoji tab: the arrows move the active cell, Enter picks it, and a
//! screen reader is told how many a search found.

use super::{GridRow, grid_rows, query, section_at};
use crate::ui::{
    State,
    announce::say_count,
    theme::{PICKER_COLUMNS, PICKER_LIMIT, PICKER_ROW_H},
};
use rune::{Key, KeyEvent, Mods, Tx};
use slack_core::{
    EmojiGroup, EmojiRef, FREQUENT, GridAt, GridKey, ListNoun, ViewState, grid_first, grid_step,
    picker_groups, search_emoji,
};
use std::{rc::Rc, sync::Arc};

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

    /// Its cell among search results, which change with the custom emoji; `None` once gone.
    pub(super) fn found_at(&self, found: &[EmojiRef]) -> Option<(usize, usize)> {
        let i = found.iter().position(|e| e.name == self.emoji.name)?;
        Some((i / PICKER_COLUMNS, i % PICKER_COLUMNS))
    }
}

/// `old`, which was in section `was`, where its emoji is now among `rows`; `None` once it is
/// gone. Its own section first.
fn moved(old: &Active, was: &str, groups: &[EmojiGroup], rows: &[GridRow]) -> Option<Active> {
    let find = |only: Option<&str>| {
        rows.iter().enumerate().find_map(|(row, r)| {
            let GridRow::Cells(g, at) = *r else {
                return None;
            };
            if only.is_some_and(|name| groups[g].name != name) {
                return None;
            }
            let cells = groups[g].emoji[at..].iter().take(PICKER_COLUMNS);
            let (col, e) = cells.enumerate().find(|(_, e)| e.name == old.emoji.name)?;
            Some(Active {
                at: GridAt { row, col },
                col,
                emoji: e.clone(),
            })
        })
    };
    find(Some(was)).or_else(|| find(None))
}

impl State {
    /// The custom emoji changed under the open picker: its sections are built again, so a
    /// removed one is neither drawn nor picked.
    pub(in crate::ui) fn picker_emoji_taken(&mut self, before: &ViewState) {
        let custom = self.view.custom_emoji.clone();
        let Some(p) = self.picker.as_mut() else {
            return;
        };
        if Arc::ptr_eq(&before.custom_emoji, &custom) {
            return;
        }
        let frequent = (p.groups.first())
            .filter(|g| g.name == FREQUENT)
            .map(|g| g.emoji.clone())
            .unwrap_or_default();
        let groups = picker_groups(&custom, &frequent, PICKER_COLUMNS);
        let rows = grid_rows(&groups);
        let there = |e: &EmojiRef| {
            let mut all = groups.iter().flat_map(|g| g.emoji.iter());
            all.any(|x| x.name == e.name)
        };
        p.hovered = p.hovered.take().filter(there);
        // A search follows its active emoji by name already.
        if query(&p.search.text).is_empty() {
            p.active = p.active.as_ref().and_then(|a| {
                let was = match p.rows.get(a.at.row) {
                    Some(GridRow::Cells(g, _)) => p.groups[*g].name,
                    _ => "",
                };
                moved(a, was, &groups, &rows)
            });
        }
        p.top = section_at(&rows, p.scroll_y);
        p.rows = Rc::new(rows);
        p.groups = Rc::new(groups);
    }

    /// An arrow key in the search field. Up and Down always move between cells; Left and Right
    /// only once one is active, else they move the caret. True when the key was taken.
    pub(super) fn picker_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        // Before the picker is borrowed: an `Arc`, so the clone is cheap.
        let custom = self.view.custom_emoji.clone();
        let Some(p) = self.picker.as_mut() else {
            return false;
        };
        let arrow = matches!(ev.key, Key::Up | Key::Down | Key::Left | Key::Right);
        if !arrow || ev.mods != Mods::NONE {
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
        let here = p.active.as_ref().and_then(|a| {
            if !searching {
                return Some(a.at);
            }
            let (row, col) = a.found_at(&found)?;
            // Where it was: the column asked for is kept.
            Some(match (row, col) == a.cell() {
                true => a.at,
                false => GridAt { row, col },
            })
        });
        let key = match ev.key {
            Key::Up => GridKey::Up,
            Key::Down => GridKey::Down,
            Key::Left if here.is_some() => GridKey::Left,
            Key::Right if here.is_some() => GridKey::Right,
            _ => return false,
        };
        let at = match here {
            Some(at) => grid_step(cells.len(), len, at, key),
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
        let custom = self.view.custom_emoji.clone();
        let active = self.picker.as_ref().and_then(|p| {
            let a = p.active.as_ref()?;
            let q = query(&p.search.text);
            let there = q.is_empty()
                || a.found_at(&search_emoji(q, PICKER_LIMIT, &custom))
                    .is_some();
            there.then(|| a.emoji.clone())
        });
        match active {
            Some(e) => self.pick_emoji(&e),
            None => self.pick_first(),
        }
    }
}
