//! The sidebar's hold (D7): a row that goes out of sight through its own state (read, muted, no
//! longer the open one) stays drawn while the pointer is over the sidebar (its header too), a
//! menu opened from it is open or the row has the keyboard focus, and folds away once none is so.
//! Changing a section's filter or collapse, or hide muted, applies at once. A row whose conversation leaves the list (closed, left) stays
//! until it has folded away, and so does a built-in section that left with it.

use super::{
    State, channel_browser::ADD_CHANNELS_KEY, folds::row_fold, row_hold, sidebar::MANAGE_MENU,
};
use rune::Tx;
use slack_core::{ChannelRow, Command, SectionKind, SidebarSection, Status, ViewState, VipCommand};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(super) struct Hold {
    /// The pointer is over the sidebar.
    pointer: bool,
    /// What core was last told ([`VipCommand::SetSidebarHeld`]).
    told: bool,
    /// The sections that got their id since they were made: that id to the one they are still
    /// drawn and folded as ([`State::drawn_as`]).
    named: HashMap<String, String>,
    /// The rows held in sight: conversation to section, as drawn.
    pub(super) rows: HashMap<String, String>,
    /// The rows that left the list and still fold away, the last to go last.
    pub(super) gone: Vec<Gone>,
    /// The sections that left the view and still fold away, the last to go last.
    pub(super) gone_sections: Vec<GoneSection>,
}

/// A section as last drawn, only the rows then in sight, and its place then.
pub(super) struct GoneSection {
    pub(super) at: usize,
    pub(super) section: SidebarSection,
}

/// The fold of a whole section, as drawn, apart from the fold of its rows.
pub(super) fn section_fold(section: &str) -> String {
    format!("section:{section}")
}

/// A row as last drawn, its section as drawn and its place in it then.
pub(super) struct Gone {
    pub(super) section: String,
    pub(super) at: usize,
    pub(super) row: ChannelRow,
}

/// A section's rows as the hold reads them.
fn sight(s: &SidebarSection) -> impl Iterator<Item = (&str, bool)> {
    s.rows.iter().map(|r| (r.id.as_str(), r.out_of_sight))
}

impl State {
    /// The id section `id` is drawn and folded under. One made here keeps the id it had until
    /// Slack gave it another, so that it stays the same element.
    pub(super) fn drawn_as<'a>(&'a self, id: &'a str) -> &'a str {
        self.hold.named.get(id).map_or(id, String::as_str)
    }

    /// Learns which section of `next` is one of the view's that just got its id. Slack's event
    /// can have added it under that id before.
    fn learn_names(&mut self, next: &ViewState) {
        let before = self.view.clone();
        if before.team_id != next.team_id {
            return;
        }
        let has = |v: &ViewState, id: &str| v.sections.iter().any(|s| s.id == id);
        let custom = |v: &'_ ViewState| -> Vec<SidebarSection> {
            let all = v.sections.iter().filter(|s| s.kind == SectionKind::Custom);
            all.cloned().collect()
        };
        for old in custom(&before) {
            if has(next, &old.id) {
                continue;
            }
            let took_rows = |s: &SidebarSection| {
                let mut rows = s.rows.iter();
                rows.any(|r| old.rows.iter().any(|o| o.id == r.id))
            };
            let new = custom(next)
                .into_iter()
                .find(|s| s.title == old.title && (!has(&before, &s.id) || took_rows(s)));
            if let Some(new) = new {
                let drawn = self.drawn_as(&old.id).to_string();
                self.hold.named.insert(new.id, drawn);
            }
        }
        self.hold.named.retain(|id, _| has(next, id));
    }

    /// The rows of `v` that `other` does not have in the same section: section as drawn,
    /// place, row.
    fn only_in<'a>(
        &self,
        v: &'a ViewState,
        other: &ViewState,
    ) -> Vec<(String, usize, &'a ChannelRow)> {
        let there: HashSet<(&str, &str)> = (other.sections.iter())
            .flat_map(|s| (s.rows.iter()).map(|r| (self.drawn_as(&s.id), r.id.as_str())))
            .collect();
        (v.sections.iter())
            .map(|s| (self.drawn_as(&s.id), s))
            .flat_map(|(id, s)| (s.rows.iter().enumerate()).map(move |(i, r)| (id, i, r)))
            .filter(|(s, _, r)| !there.contains(&(*s, r.id.as_str())))
            .map(|(s, i, r)| (s.to_string(), i, r))
            .collect()
    }

    /// Whether the sidebar draws `r`.
    pub(super) fn row_drawn(&self, r: &ChannelRow) -> bool {
        !r.out_of_sight || self.hold.rows.contains_key(&r.id)
    }

    /// The pointer is over the sidebar, or the Manage menu or one about a row or header of
    /// the list is open, or something of it is dragged.
    fn holds_rows(&self) -> bool {
        self.hold.pointer
            || self.arrange.dragging()
            || self.menu_is_keyed(MANAGE_MENU)
            || self.menu_target().is_some_and(|t| {
                t == ADD_CHANNELS_KEY
                    || (self.view.sections.iter())
                        .any(|s| s.id == t || s.rows.iter().any(|r| r.id == t))
            })
    }

    /// Before `next` replaces the view: which of its rows are held.
    pub(super) fn hold_view_taken(&mut self, next: &ViewState) {
        if self.taking_hidden {
            return;
        }
        self.learn_names(next);
        let before = self.view.clone();
        let mut rows = HashMap::new();
        if before.team_id == next.team_id && before.hide_muted == next.hide_muted {
            let loaded = before.status != Status::Loading;
            let holds = self.holds_rows();
            let keyed = self.sidebar_window.keyed.as_deref();
            for sec in &next.sections {
                let id = self.drawn_as(&sec.id);
                let mut old = before.sections.iter();
                let Some(old) = old.find(|s| self.drawn_as(&s.id) == id) else {
                    continue;
                };
                if old.collapsed != sec.collapsed || old.effective_show != sec.effective_show {
                    continue;
                }
                let held = row_hold::held(
                    sight(old),
                    sight(sec),
                    |row| self.hold.rows.get(row).is_some_and(|s| s == id),
                    |row| loaded && (holds || keyed == Some(row)),
                );
                rows.extend(held.map(|row| (row.to_string(), id.to_string())));
            }
        }
        self.hold.rows = rows;
    }

    /// One conversation left the list, came into it or moved to another section: its row folds
    /// out, in, or both, or the whole section when it goes or comes with it. Several at once (a
    /// sync, a bulk move) land at once. `held` is the hold before this view.
    pub(super) fn fold_gone_or_new(
        &mut self,
        before: &ViewState,
        held: &HashMap<String, String>,
        tx: &mut Tx,
    ) {
        let after = self.view.clone();
        let left = self.only_in(before, &after);
        let new = self.only_in(&after, before);
        let (left, new) = match (&left[..], &new[..]) {
            ([l], []) => (Some(l), None),
            ([], [n]) => (None, Some(n)),
            ([l], [n]) if l.2.id == n.2.id => (Some(l), Some(n)),
            _ => return,
        };
        let has = |s: &State, v: &ViewState, id: &str| {
            let mut sections = v.sections.iter();
            sections.any(|sec| s.drawn_as(&sec.id) == id)
        };
        let mut folds = Vec::new();
        if let Some((section, at, row)) = left {
            if !has(self, &after, section) {
                self.keep_section(before, held, section);
                folds.push(section_fold(section));
            } else if !row.out_of_sight || held.contains_key(&row.id) {
                self.hold.gone.push(Gone {
                    section: section.clone(),
                    at: *at,
                    row: (*row).clone(),
                });
                folds.push(row_fold(section, &row.id));
            }
        }
        if let Some((section, _, row)) = new {
            if !has(self, before, section) {
                folds.push(section_fold(section));
            } else if self.row_drawn(row) {
                folds.push(row_fold(section, &row.id));
            }
        }
        for fold in folds {
            self.fold_flips(&fold, tx);
        }
    }

    /// Keeps the section of `before` drawn as `id` as it was, to fold away.
    fn keep_section(&mut self, before: &ViewState, held: &HashMap<String, String>, id: &str) {
        let mut sections = before.sections.iter();
        let Some(at) = sections.position(|s| self.drawn_as(&s.id) == id) else {
            return;
        };
        let mut section = before.sections[at].clone();
        section
            .rows
            .retain(|r| !r.out_of_sight || held.contains_key(&r.id));
        for r in &mut section.rows {
            r.out_of_sight = false;
        }
        self.hold.gone_sections.push(GoneSection { at, section });
    }

    /// Forgets the rows and sections that have folded away or are in the view again.
    pub(super) fn drop_gone(&mut self) {
        let view = self.view.clone();
        let mut gone = std::mem::take(&mut self.hold.gone);
        gone.retain(|g| {
            let mut rows = (view.sections.iter())
                .filter(|s| self.drawn_as(&s.id) == g.section)
                .flat_map(|s| &s.rows);
            self.fold_moving(&row_fold(&g.section, &g.row.id)) && !rows.any(|r| r.id == g.row.id)
        });
        self.hold.gone = gone;
        let mut gone = std::mem::take(&mut self.hold.gone_sections);
        gone.retain(|g| {
            let id = self.drawn_as(&g.section.id);
            let mut sections = view.sections.iter();
            self.fold_moving(&section_fold(id)) && !sections.any(|s| self.drawn_as(&s.id) == id)
        });
        self.hold.gone_sections = gone;
    }

    /// The pointer entered or left the sidebar.
    pub(super) fn sidebar_pointer(&mut self, inside: bool, tx: &mut Tx) {
        self.hold.pointer = inside;
        self.release_hold(tx);
    }

    /// Tells core when the sidebar starts or stops being held: it keeps a read row in "VIP
    /// unreads" until then.
    pub(super) fn tell_held(&mut self) {
        self.set_held(self.holds_rows());
    }

    /// The same, saying `held`: false before the workspace goes out of sight.
    pub(super) fn set_held(&mut self, held: bool) {
        if held != std::mem::replace(&mut self.hold.told, held) {
            self.command(Command::Vip(VipCommand::SetSidebarHeld(held)));
        }
    }

    /// Folds the held rows away once nothing holds them, all but the keyed one.
    pub(super) fn release_hold(&mut self, tx: &mut Tx) {
        self.tell_held();
        if self.holds_rows() {
            return;
        }
        let mut rows = std::mem::take(&mut self.hold.rows);
        if let Some(kept) = (self.sidebar_window.keyed.as_ref()).and_then(|k| rows.remove_entry(k))
        {
            self.hold.rows.insert(kept.0, kept.1);
        }
        self.fold_released(rows.into_iter().map(|(row, section)| (section, row)), tx);
    }
}
