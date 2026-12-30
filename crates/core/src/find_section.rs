//! "Find in section": the conversations of one sidebar section that answer to what is typed,
//! those its filter, the fold or "Hide muted" keeps out of sight included.

use crate::view::{ChannelRow, SidebarSection};
use crate::views::name_matches;

/// The rows of section `id` that answer to `query`, in sidebar order; all of them for a blank
/// one. A row "VIP unreads" has lifted out of the section still belongs to it.
pub fn find_in_section<'a>(
    sections: &'a [SidebarSection],
    id: &'a str,
    query: &'a str,
) -> impl Iterator<Item = &'a ChannelRow> {
    sections.iter().flat_map(move |sec| {
        sec.rows
            .iter()
            .filter(move |r| r.real_section(sec).0 == id && answers(r, query))
    })
}

fn answers(r: &ChannelRow, query: &str) -> bool {
    let names: Vec<String> = [&r.name, &r.second_name]
        .into_iter()
        .chain(&r.aliases)
        .filter(|n| !n.is_empty())
        .cloned()
        .collect();
    name_matches(&names, query)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RealSection;
    use crate::view::ChannelKind;
    use crate::view_sidebar::{SectionKind, Show, Sort};

    fn row(id: &str, name: &str) -> ChannelRow {
        ChannelRow {
            id: id.into(),
            name: name.into(),
            kind: ChannelKind::Channel,
            unread: false,
            mentions: 0,
            avatar: None,
            has_draft: false,
            last_activity: None,
            member_count: 0,
            muted: false,
            presence: None,
            out_of_sight: false,
            starred: false,
            status: None,
            a11y_label: String::new(),
            general: false,
            second_name: String::new(),
            search_name: String::new(),
            last_message: String::new(),
            aliases: Vec::new(),
            home: SectionKind::Channels,
            vip: false,
            vip_can_change: false,
            lifted_from: None,
            peer: None,
        }
    }

    fn section(id: &str, kind: SectionKind, rows: Vec<ChannelRow>) -> SidebarSection {
        SidebarSection {
            title: id.into(),
            rows,
            id: id.into(),
            kind,
            collapsed: true,
            show: None,
            effective_show: Show::Unreads,
            can_rename: false,
            can_delete: false,
            emoji: None,
            sort: None,
            effective_sort: Sort::Alphabetical,
            can_move_up: false,
            can_move_down: false,
        }
    }

    #[test]
    fn one_section_with_what_it_keeps_out_of_sight() {
        let mut hidden = row("H", "proj-hidden");
        hidden.out_of_sight = true;
        let mut lifted = row("V", "proj-vip");
        lifted.lifted_from = Some(RealSection {
            id: "mine".into(),
            kind: SectionKind::Custom,
        });
        let sections = [
            section("vip", SectionKind::Vip, vec![lifted]),
            section(
                "mine",
                SectionKind::Custom,
                vec![hidden, row("R", "random")],
            ),
            section("chan", SectionKind::Channels, vec![row("O", "proj-other")]),
        ];
        let ids = |query| {
            find_in_section(&sections, "mine", query)
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids("proj"), ["V", "H"]);
        assert_eq!(ids("  "), ["V", "H", "R"]);
        assert!(ids("zzz").is_empty());
    }
}
