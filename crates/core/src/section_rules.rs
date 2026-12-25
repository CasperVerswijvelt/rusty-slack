//! Where sections and their rows may go: the local order over Slack's list, one step moves, and
//! what dropping a row on a section means.

use crate::arrange::{Newcomer, Side, remembered, stepped};
use crate::sync::{Command, PENDING, ViewState};
use crate::view::{ChannelRow, SidebarSection};
use crate::view_sidebar::{SectionKind, SidebarLayout, Sort, list_order};
use slack_store::SectionRecord;

/// The built-in sections the sidebar has even when Slack's list lacks them, with the id they
/// then show under.
pub(crate) const BUILT_INS: [(SectionKind, &str); 3] = [
    (SectionKind::Channels, "channels"),
    (SectionKind::DirectMessages, "direct_messages"),
    (SectionKind::Apps, "recent_apps"),
];

/// What the local order and sorts know a section by: a fixed name for a built-in, whatever
/// Slack's id for it is, else the id.
pub(crate) fn section_key(kind: SectionKind, id: &str) -> String {
    match kind {
        SectionKind::Starred => "starred",
        SectionKind::Channels => "channels",
        SectionKind::DirectMessages => "direct_messages",
        SectionKind::Apps => "apps",
        SectionKind::Vip | SectionKind::Custom | SectionKind::Other => id,
    }
    .to_owned()
}

/// A section the sidebar can show, in no list when Slack's lacks it.
pub(crate) struct Known<'a> {
    pub id: &'a str,
    pub kind: SectionKind,
    pub rec: Option<&'a SectionRecord>,
}

/// Every section in Slack's order, hidden and empty ones too, then the built-ins it lacks.
pub(crate) fn all_sections(list: Option<&[SectionRecord]>) -> Vec<Known<'_>> {
    let mut out: Vec<Known> = list_order(list.unwrap_or_default())
        .into_iter()
        .map(|s| Known {
            id: &s.id,
            kind: SectionKind::from_wire(&s.kind),
            rec: Some(s),
        })
        .collect();
    for (kind, id) in BUILT_INS {
        if !out.iter().any(|s| s.kind == kind) {
            out.push(Known {
                id,
                kind,
                rec: None,
            });
        }
    }
    out
}

impl SidebarLayout {
    /// The local order with every section of now in it.
    pub(crate) fn full_order(&self) -> Vec<String> {
        let base: Vec<String> = all_sections(self.sections.as_deref())
            .iter()
            .map(|s| section_key(s.kind, s.id))
            .collect();
        remembered(&base, &self.order, Newcomer::AfterNeighbour)
    }

    /// The key of the section shown as `id`.
    pub(crate) fn key_of(&self, id: &str) -> Option<String> {
        let all = all_sections(self.sections.as_deref());
        let s = all.iter().find(|s| s.id == id)?;
        Some(section_key(s.kind, s.id))
    }

    /// The sort in force in a section with the choice `own`.
    pub(crate) fn sort_in(&self, kind: SectionKind, own: Option<Sort>) -> Sort {
        own.unwrap_or(match kind {
            // Slack sorts direct messages by recent activity whatever the pref (D3).
            SectionKind::DirectMessages => Sort::Recent,
            _ => self.sort,
        })
    }
}

/// The shown section one step above or below `id`, and the side of it to go to. Sections with
/// one key are one place.
pub(crate) fn step(sections: &[SidebarSection], id: &str, up: bool) -> Option<(String, Side)> {
    let key = |s: &SidebarSection| section_key(s.kind, &s.id);
    let movable = || sections.iter().filter(|s| s.kind != SectionKind::Vip);
    // Each key once.
    let all: Vec<String> = movable().map(key).collect();
    let shown = remembered(&[], &all, Newcomer::Last);
    let item = key(movable().find(|s| s.id == id)?);
    let (anchor, side) = stepped(&shown, &item, up)?;
    let anchor = sections.iter().find(|s| key(s) == anchor)?;
    Some((anchor.id.clone(), side))
}

impl ViewState {
    /// Whether every section that can fold is folded: what "Expand all sections" goes by.
    pub fn all_collapsed(&self) -> bool {
        let mut folding = self.sections.iter().filter(|s| s.kind != SectionKind::Vip);
        folding.all(|s| s.collapsed)
    }

    /// What "Move section up" (or down) sends; `None` at the end.
    pub fn section_step(&self, id: &str, up: bool) -> Option<Command> {
        let (anchor, side) = step(&self.sections, id, up)?;
        Some(Command::MoveSection {
            section: id.to_owned(),
            anchor,
            side,
        })
    }
}

/// What dropping a row on a section does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SectionDrop {
    Star,
    /// Into the custom section of this id.
    Into(String),
    /// Out of its section, back to the built-in one.
    Home,
}

impl SectionDrop {
    pub fn command(self, channels: Vec<String>) -> Command {
        match self {
            SectionDrop::Star => Command::SetStarred {
                channels,
                starred: true,
            },
            SectionDrop::Into(section) => Command::MoveToSection { channels, section },
            SectionDrop::Home => Command::MoveHome { channels },
        }
    }
}

/// What dropping `row` of section `from` on section `to` does, `None` when `to` does not take
/// it: its own section, a built-in one of another kind, or one that waits for its id.
pub fn drop_on(
    row: &ChannelRow,
    from: &SidebarSection,
    to: &SidebarSection,
) -> Option<SectionDrop> {
    let (from_id, from_kind) = row.real_section(from);
    if from_id == to.id {
        return None;
    }
    match to.kind {
        SectionKind::Vip => None,
        SectionKind::Starred => (from_kind != to.kind).then_some(SectionDrop::Star),
        SectionKind::Custom => {
            (!to.id.starts_with(PENDING)).then(|| SectionDrop::Into(to.id.clone()))
        }
        SectionKind::Channels | SectionKind::DirectMessages | SectionKind::Apps => {
            (to.kind == row.home && from_kind != to.kind).then_some(SectionDrop::Home)
        }
        SectionKind::Other => None,
    }
}
