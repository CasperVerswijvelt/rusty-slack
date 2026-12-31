//! The Unreads view limited to chosen sidebar sections.

use super::{UnreadEmpty, UnreadFilter, UnreadList};
use crate::model::{Model, Names};
use crate::section_rules::{all_sections, section_key};
use crate::view::SidebarSection;
use crate::view_sidebar::{SectionKind, section_title, sidebar};
use std::collections::HashSet;

/// A sidebar section the view can be limited to.
#[derive(Debug, Clone, PartialEq)]
pub struct UnreadSection {
    pub id: String,
    pub title: String,
    pub on: bool,
}

/// What "mark as read" in the view covers: the filter and, when any, the sections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadScope {
    pub filter: UnreadFilter,
    /// Ids of sidebar sections; empty for all of them.
    pub sections: Vec<String>,
}

impl From<UnreadFilter> for UnreadScope {
    fn from(filter: UnreadFilter) -> Self {
        Self {
            filter,
            sections: Vec::new(),
        }
    }
}

impl UnreadScope {
    /// Whether it covers every conversation.
    pub fn is_everything(&self) -> bool {
        self.filter == UnreadFilter::All && self.sections.is_empty()
    }

    /// The header's mark button.
    pub fn mark_label(&self) -> &'static str {
        match self.sections.is_empty() {
            true => self.filter.mark_label(),
            false => "Mark Shown Messages Read",
        }
    }

    /// The title and body of the confirm before marking.
    pub fn mark_question(&self) -> (&'static str, &'static str) {
        match self.sections.is_empty() {
            true => self.filter.mark_question(),
            false => (
                "Mark these messages as read?",
                "This marks as read the unread conversations your filter shows in the chosen sections.",
            ),
        }
    }

    pub(crate) fn marked_toast(&self) -> &'static str {
        match self.sections.is_empty() {
            true => self.filter.marked_toast(),
            false => "Marked shown messages as read",
        }
    }
}

impl UnreadList {
    pub fn scope(&self) -> UnreadScope {
        let on = self.sections.iter().filter(|s| s.on);
        UnreadScope {
            filter: self.filter,
            sections: on.map(|s| s.id.clone()).collect(),
        }
    }

    /// Whether the header's mark button has anything to mark. Limited to sections it covers
    /// only what is shown, so with more left to load there is nothing.
    pub fn can_mark(&self) -> bool {
        match self.empty {
            None => true,
            Some(UnreadEmpty::More) => self.sections.iter().all(|s| !s.on),
            Some(_) => false,
        }
    }

    /// The text of the button that chooses sections.
    pub fn sections_label(&self) -> String {
        let mut on = self.sections.iter().filter(|s| s.on);
        match (on.next(), on.count()) {
            (None, _) => "Sections: All".into(),
            (Some(s), 0) => format!("Sections: {}", s.title),
            (Some(_), more) => format!("Sections: {}", more + 1),
        }
    }

    /// The heading of the view when nothing unread matches.
    pub fn empty_heading(&self) -> &'static str {
        match self.sections.iter().any(|s| s.on) {
            true => "No unread messages in these sections",
            false => self.filter.empty_heading(),
        }
    }
}

impl Model {
    /// The sections as the sidebar fills them, with nothing lifted out.
    fn filled_sections(&self) -> Vec<SidebarSection> {
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let selected = self.open.selected.as_deref();
        let closed = self.closed.ids();
        sidebar(&self.convs, &self.layout, selected, &closed, &names)
    }

    /// Each section's id and name, cheap enough to notice a change by.
    pub(crate) fn section_names(&self) -> Vec<(String, String)> {
        all_sections(self.layout.sections.as_deref())
            .into_iter()
            .map(|s| {
                (
                    s.id.into(),
                    s.rec.map_or_else(String::new, |r| r.name.clone()),
                )
            })
            .collect()
    }

    /// The chosen sections that are still there: a deleted one falls out.
    pub(crate) fn unread_sections_on(&self) -> Vec<String> {
        let all = all_sections(self.layout.sections.as_deref());
        let there = |id: &&String| all.iter().any(|s| s.id == id.as_str());
        self.unread_sections.iter().filter(there).cloned().collect()
    }

    /// The conversations in the sections `ids`; none for a section that is gone.
    pub(crate) fn conversations_in(&self, ids: &[String]) -> HashSet<String> {
        self.filled_sections()
            .into_iter()
            .filter(|s| ids.contains(&s.id))
            .flat_map(|s| s.rows)
            .map(|r| r.id)
            .collect()
    }

    /// What the view is limited to; `None` while no chosen section is there.
    pub(crate) fn unread_members(&self) -> Option<HashSet<String>> {
        let on = self.unread_sections_on();
        (!on.is_empty()).then(|| self.conversations_in(&on))
    }

    /// Chooses or drops section `id`; `None` shows all again.
    pub(crate) fn choose_unread_section(&mut self, id: Option<String>) {
        let Some(id) = id else {
            return self.unread_sections.clear();
        };
        let mut on = self.unread_sections_on();
        match on.iter().position(|s| *s == id) {
            Some(at) => {
                on.remove(at);
            }
            None => on.push(id),
        }
        self.unread_sections = on;
    }

    /// The menu's entries, in sidebar order.
    pub(crate) fn unread_section_choices(&self) -> Vec<UnreadSection> {
        let on = self.unread_sections_on();
        let filled = self.filled_sections();
        let mut out: Vec<(String, UnreadSection)> = filled
            .into_iter()
            .filter(|s| s.kind != SectionKind::Vip)
            .map(|s| {
                let choice = UnreadSection {
                    on: on.contains(&s.id),
                    id: s.id,
                    title: s.title,
                };
                (section_key(s.kind, &choice.id), choice)
            })
            .collect();
        // A chosen one the sidebar leaves out while it is empty stays chosen.
        for s in all_sections(self.layout.sections.as_deref()) {
            let chosen = on.iter().any(|id| id == s.id);
            if chosen && !out.iter().any(|(_, c)| c.id == s.id) {
                let (name, wire) = s.rec.map_or(("", s.id), |r| (&r.name, &r.kind));
                let choice = UnreadSection {
                    on: true,
                    id: s.id.into(),
                    title: section_title(s.kind, name, wire),
                };
                out.push((section_key(s.kind, s.id), choice));
            }
        }
        let order = self.layout.full_order();
        out.sort_by_cached_key(|(key, _)| order.iter().position(|k| k == key));
        out.into_iter().map(|(_, choice)| choice).collect()
    }
}
