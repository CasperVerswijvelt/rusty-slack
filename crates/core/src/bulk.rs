//! "Bulk manage conversations": which conversations the dialog lists, which
//! are checked, and what one "Move to…" sends.

use crate::sync::{Command, PENDING};
use crate::view::{ChannelRow, SidebarSection};
use crate::view_sidebar::SectionKind;
use crate::views::name_matches;
use std::collections::HashSet;

/// A listed conversation: where its row is in the sidebar, and the section it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BulkEntry {
    pub section: usize,
    pub row: usize,
    /// `section`, except for a row of "VIP unreads".
    pub home: usize,
}

/// Where "Move to…" sends the checked conversations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BulkTarget {
    Starred,
    /// A custom section, by id.
    Section(String),
    /// Out of Starred and custom sections.
    Home,
}

/// The conversations matching `query`, by the sections they belong to in sidebar order,
/// hidden ones too, each once.
pub fn bulk_entries(sections: &[SidebarSection], query: &str) -> Vec<BulkEntry> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (section, s) in sections.iter().enumerate() {
        for (row, r) in s.rows.iter().enumerate() {
            if seen.insert(r.id.as_str()) && matches(r, query) {
                let (home, _) = r.real_section(s);
                let home = sections.iter().position(|s| s.id == home);
                let home = home.unwrap_or(section);
                out.push(BulkEntry { section, row, home });
            }
        }
    }
    out.sort_by_key(|e| e.home);
    out
}

fn matches(r: &ChannelRow, query: &str) -> bool {
    let names: Vec<String> = [&r.name, &r.second_name]
        .into_iter()
        .chain(&r.aliases)
        .filter(|n| !n.is_empty())
        .cloned()
        .collect();
    name_matches(&names, query)
}

/// The custom sections a move can name, in sidebar order, as (id, title).
pub fn bulk_sections(sections: &[SidebarSection]) -> Vec<(String, String)> {
    sections
        .iter()
        .filter(|s| s.kind == SectionKind::Custom && !s.id.starts_with(PENDING))
        .map(|s| (s.id.clone(), s.title.clone()))
        .collect()
}

/// How many are checked: "2 selected".
pub fn selected_label(n: usize) -> String {
    format!("{n} selected")
}

/// The checked conversations. A filter never unchecks one.
#[derive(Debug, Clone, Default)]
pub struct BulkSelection(HashSet<String>);

impl BulkSelection {
    pub fn toggle(&mut self, id: &str) {
        if !self.0.remove(id) {
            self.0.insert(id.to_owned());
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        self.0.contains(id)
    }

    /// The checked conversations the sidebar still lists, in its order.
    pub fn ids(&self, sections: &[SidebarSection]) -> Vec<String> {
        bulk_entries(sections, "")
            .into_iter()
            .map(|e| &sections[e.section].rows[e.row].id)
            .filter(|id| self.contains(id))
            .cloned()
            .collect()
    }

    /// The one command that moves the checked ones to `target`, without those already there;
    /// `None` when that leaves none.
    pub fn command(&self, sections: &[SidebarSection], target: &BulkTarget) -> Option<Command> {
        let mut channels = self.ids(sections);
        channels.retain(|id| {
            let listed = || {
                let rows = sections
                    .iter()
                    .flat_map(|s| s.rows.iter().map(move |r| (s, r)));
                rows.filter(|(_, r)| r.id == *id)
            };
            match target {
                BulkTarget::Starred => !listed().any(|(_, r)| r.starred),
                BulkTarget::Section(to) => !listed().any(|(s, r)| r.real_section(s).0 == to),
                BulkTarget::Home => listed().any(|(s, r)| {
                    let kind = r.real_section(s).1;
                    matches!(kind, SectionKind::Starred | SectionKind::Custom)
                }),
            }
        });
        if channels.is_empty() {
            return None;
        }
        Some(match target {
            BulkTarget::Starred => Command::SetStarred {
                channels,
                starred: true,
            },
            BulkTarget::Section(section) => Command::MoveToSection {
                channels,
                section: section.clone(),
            },
            BulkTarget::Home => Command::MoveHome { channels },
        })
    }
}

#[cfg(test)]
mod tests;
