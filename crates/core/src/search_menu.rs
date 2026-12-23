//! The menu under the search field: rows ready to draw, each with its action and the row that
//! starts selected. The jump window's matcher ranks the conversations ([`jump_results`]).

use crate::autocomplete::AcData;
use crate::jump::{JUMP_LIMIT, JumpItem, JumpKind, jump_results};
use crate::search_ui::{
    HintKind, SearchHint, has_filter, names_in_full, prefill_of, search_hints, word_at_caret,
};
use crate::sync::ViewState;

/// Recent searches the empty field shows.
pub const SHOWN_SEARCHES: usize = 3;
/// Recent conversations the empty field shows: with the searches and the modifiers the whole
/// menu fits a 800 pt window.
pub const SHOWN_CONVERSATIONS: usize = 4;

/// How the menu opened: Cmd+K preselects a conversation, a click on the bar the first row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuOpen {
    Shortcut,
    Click,
}

/// What a modifier row draws as its icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuModifier {
    From,
    In,
    Has,
    Date,
}

#[derive(Debug, Clone, PartialEq)]
pub enum MenuLead {
    Search,
    SearchInConversation,
    /// A recent search.
    Recent,
    Modifier(MenuModifier),
    /// A person, channel or group: its avatar, tile or count mark. A group has `members`.
    Conversation(JumpItem),
}

/// What Enter or a click on the row does.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuAction {
    /// Put the text in the field and search it.
    Search(String),
    /// The same, with the open conversation's `in:` filter already in the text.
    SearchInConversation(String),
    /// Open the conversation (id).
    Open(String),
    /// Replace the word at the caret as the hint says.
    Complete(SearchHint),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MenuRow {
    /// Stable per row, for scrolling it into view.
    pub key: String,
    pub lead: MenuLead,
    /// Muted text before the label (`from:@`).
    pub pre: String,
    pub label: String,
    /// Chars of `label` to draw bold.
    pub hits: Vec<usize>,
    /// Muted text after a dot: a real name, a day, what a modifier takes.
    pub tail: String,
    pub action: MenuAction,
}

/// Rows are the bulk of a menu: boxing each would only add allocations.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum MenuItem {
    Heading(&'static str),
    Divider,
    Row(MenuRow),
}

#[derive(Debug, Clone, PartialEq)]
pub struct SearchMenu {
    pub items: Vec<MenuItem>,
    /// The row that starts selected, counting rows only.
    pub selected: usize,
}

impl SearchMenu {
    pub fn rows(&self) -> impl Iterator<Item = &MenuRow> {
        self.items.iter().filter_map(|i| match i {
            MenuItem::Row(r) => Some(r),
            _ => None,
        })
    }
}

impl ViewState {
    /// The menu for the field holding `text` with its caret at byte `caret`. The text is
    /// private: never log it.
    pub fn search_menu(&self, text: &str, caret: usize, open: MenuOpen) -> SearchMenu {
        let items = self.jump_items();
        let current = self
            .selected
            .as_deref()
            .and_then(|id| items.iter().find(|i| i.id == id));
        search_menu(
            &items,
            &self.recents,
            &self.searches,
            current,
            text,
            caret,
            open,
            &self.autocomplete,
        )
    }
}

/// The menu over `items`, with `current` the open conversation, `searches` the recent ones
/// (newest first), `recents` the opened conversations and `known` what the cache holds.
#[allow(clippy::too_many_arguments)]
pub fn search_menu(
    items: &[JumpItem],
    recents: &[String],
    searches: &[String],
    current: Option<&JumpItem>,
    text: &str,
    caret: usize,
    open: MenuOpen,
    known: &AcData,
) -> SearchMenu {
    let query = text.trim();
    let mut out: Vec<MenuItem> = Vec::new();
    let mut best: Option<String> = None;
    if query.is_empty() {
        let shown: Vec<&String> = searches.iter().take(SHOWN_SEARCHES).collect();
        if !shown.is_empty() {
            out.push(MenuItem::Heading("Recent searches"));
        }
        out.extend(shown.into_iter().map(|q| {
            MenuItem::Row(MenuRow {
                key: format!("recent-search-{q}"),
                lead: MenuLead::Recent,
                pre: String::new(),
                label: q.clone(),
                hits: Vec::new(),
                tail: String::new(),
                action: MenuAction::Search(q.clone()),
            })
        }));
        let convs = jump_results("", items, recents, SHOWN_CONVERSATIONS);
        if !convs.is_empty() {
            out.push(MenuItem::Heading("Recent conversations"));
        }
        best = convs.first().map(|r| r.item.id.clone());
        out.extend(
            convs
                .into_iter()
                .map(|r| MenuItem::Row(conv_row(r.item, r.matched))),
        );
        out.push(MenuItem::Heading("Narrow your search"));
        out.extend(
            search_hints("", 0, items)
                .into_iter()
                .map(|h| MenuItem::Row(hint_row(h, "", items))),
        );
        return finish(out, best, open);
    }
    let caret = text.floor_char_boundary(caret.min(text.len()));
    let token = word_at_caret(text, caret);
    if let Some((_, value)) = token.split_once(':') {
        let hints = search_hints(text, caret, items);
        if !hints.is_empty() {
            // A name typed in full searches on Enter; longer names stay on offer under it.
            if names_in_full(text, caret, items, known) {
                out.push(MenuItem::Row(search_row(
                    "show",
                    MenuLead::Search,
                    "Show results for: ",
                    query,
                    MenuAction::Search(query.to_string()),
                )));
                out.push(MenuItem::Divider);
            }
            out.extend(
                hints
                    .into_iter()
                    .map(|h| MenuItem::Row(hint_row(h, value, items))),
            );
            return finish(out, None, open);
        }
    }
    out.push(MenuItem::Row(search_row(
        "show",
        MenuLead::Search,
        "Show results for: ",
        query,
        MenuAction::Search(query.to_string()),
    )));
    if let Some(c) = current {
        let scope = prefill_of(c);
        if !scope.is_empty() {
            let place = match c.kind {
                JumpKind::Channel | JumpKind::PrivateChannel => "channel",
                _ => "conversation",
            };
            out.push(MenuItem::Row(search_row(
                "show-scoped",
                MenuLead::SearchInConversation,
                &format!("Show results in this {place} for: "),
                query,
                MenuAction::SearchInConversation(format!("{scope}{query}")),
            )));
        }
    }
    // What the conversations match: the word at the caret when the text has filters.
    let q = if text.contains(':') { token } else { query };
    if !q.trim().is_empty() {
        let ranked = jump_results(q, items, recents, JUMP_LIMIT);
        // With a filter in the text Enter searches, as the text says what is wanted.
        if !has_filter(text) {
            best = ranked.first().map(|r| r.item.id.clone());
        }
        // The jump window's rows, grouped: people, channels, groups. Rank order inside.
        let group = |k: JumpKind| match k {
            JumpKind::Dm => 0,
            JumpKind::Channel | JumpKind::PrivateChannel => 1,
            JumpKind::GroupDm => 2,
        };
        let mut rows: Vec<_> = ranked.into_iter().collect();
        rows.sort_by_key(|r| group(r.item.kind));
        if !rows.is_empty() {
            out.push(MenuItem::Divider);
            out.extend(
                rows.into_iter()
                    .map(|r| MenuItem::Row(conv_row(r.item, r.matched))),
            );
        }
        let mods: Vec<MenuRow> = search_hints(text, caret, items)
            .into_iter()
            .filter(|h| h.kind == HintKind::Modifier)
            .take(2)
            .map(|h| hint_row(h, q, items))
            .collect();
        if !mods.is_empty() {
            out.push(MenuItem::Divider);
            out.extend(mods.into_iter().map(MenuItem::Row));
        }
    }
    finish(out, best, open)
}

/// Sets the start selection: the first row for a click; for the shortcut the row opening
/// conversation `best`, else the first row.
fn finish(items: Vec<MenuItem>, best: Option<String>, open: MenuOpen) -> SearchMenu {
    let at = |id: &str| {
        items
            .iter()
            .filter_map(|i| match i {
                MenuItem::Row(r) => Some(r),
                _ => None,
            })
            .position(|r| r.action == MenuAction::Open(id.to_string()))
    };
    let selected = match (open, &best) {
        (MenuOpen::Shortcut, Some(id)) => at(id).unwrap_or(0),
        _ => 0,
    };
    SearchMenu { items, selected }
}

fn search_row(key: &str, lead: MenuLead, prefix: &str, query: &str, action: MenuAction) -> MenuRow {
    let start = prefix.chars().count();
    MenuRow {
        key: key.into(),
        lead,
        pre: String::new(),
        label: format!("{prefix}{query}"),
        hits: (start..start + query.chars().count()).collect(),
        tail: String::new(),
        action,
    }
}

fn conv_row(item: JumpItem, hits: Vec<usize>) -> MenuRow {
    let tail = match item.kind {
        JumpKind::Dm => item.second_name.clone(),
        JumpKind::GroupDm => item.last_message.clone(),
        _ => String::new(),
    };
    let tail = if tail == item.label {
        String::new()
    } else {
        tail
    };
    MenuRow {
        key: format!("conv-{}", item.id),
        pre: String::new(),
        label: item.label.clone(),
        hits,
        tail,
        action: MenuAction::Open(item.id.clone()),
        lead: MenuLead::Conversation(item),
    }
}

/// A completion row: `from:@Ann` is `from:@` then `Ann`; `value` is what was typed after the
/// colon, bold in the name.
fn hint_row(h: SearchHint, value: &str, items: &[JumpItem]) -> MenuRow {
    let (pre, label) = match h.label.split_once(':') {
        Some((m, rest)) if !rest.is_empty() => {
            let mark = if rest.starts_with(['@', '#']) {
                &rest[..1]
            } else {
                ""
            };
            (
                format!("{m}:{mark}"),
                rest.trim_start_matches(['@', '#']).to_string(),
            )
        }
        _ => (String::new(), h.label.clone()),
    };
    let kind = match h.kind {
        HintKind::Person => Some(JumpKind::Dm),
        HintKind::Channel => Some(JumpKind::Channel),
        HintKind::Modifier => None,
    };
    let found = kind.and_then(|k| {
        items.iter().find(|i| {
            i.label == label
                && (h.id.is_empty() || i.id == h.id)
                && match k {
                    JumpKind::Dm => i.kind == JumpKind::Dm,
                    _ => matches!(i.kind, JumpKind::Channel | JumpKind::PrivateChannel),
                }
        })
    });
    let value = value.trim_matches('"').trim_start_matches(['@', '#']);
    let hits = match found {
        Some(i) if !value.is_empty() => jump_results(value, std::slice::from_ref(i), &[], 1)
            .pop()
            .map(|r| r.matched)
            .unwrap_or_default(),
        _ => Vec::new(),
    };
    let (lead, tail) = match found {
        Some(i) => {
            let real = if i.second_name == i.label {
                String::new()
            } else {
                i.second_name.clone()
            };
            (MenuLead::Conversation(i.clone()), real)
        }
        None => {
            let name = h.label.trim_start_matches('-');
            let m = match name.split(':').next().unwrap_or("") {
                "from" => MenuModifier::From,
                "in" => MenuModifier::In,
                "has" => MenuModifier::Has,
                _ => MenuModifier::Date,
            };
            (MenuLead::Modifier(m), h.detail.clone())
        }
    };
    MenuRow {
        key: format!("hint-{}{}", h.label, h.id),
        lead,
        pre,
        label,
        hits,
        tail,
        action: MenuAction::Complete(h),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`super::search_menu`] with an empty cache.
    fn search_menu(
        items: &[JumpItem],
        recents: &[String],
        searches: &[String],
        current: Option<&JumpItem>,
        text: &str,
        caret: usize,
        open: MenuOpen,
    ) -> SearchMenu {
        let known = AcData::default();
        super::search_menu(items, recents, searches, current, text, caret, open, &known)
    }

    fn item(id: &str, label: &str, kind: JumpKind) -> JumpItem {
        JumpItem {
            id: id.into(),
            label: label.into(),
            kind,
            avatar: None,
            tile: String::new(),
            unread: false,
            presence: None,
            second_name: String::new(),
            search_name: String::new(),
            members: 0,
            last_message: String::new(),
            aliases: Vec::new(),
        }
    }

    fn person(id: &str, label: &str, real: &str) -> JumpItem {
        JumpItem {
            second_name: real.into(),
            ..item(id, label, JumpKind::Dm)
        }
    }

    fn group(id: &str, label: &str, members: u32, day: &str) -> JumpItem {
        JumpItem {
            members,
            last_message: day.into(),
            ..item(id, label, JumpKind::GroupDm)
        }
    }

    fn world() -> Vec<JumpItem> {
        vec![
            item("C1", "growth", JumpKind::Channel),
            person("D1", "Greta", "Greta Lindqvist"),
            item("C2", "grafana-alerts", JumpKind::Channel),
            group("G1", "Greta, Grigor", 3, "17 Apr"),
            item("C3", "grants-private", JumpKind::PrivateChannel),
            person("D2", "grigor", "Grigor Petrov"),
            item("C4", "design", JumpKind::Channel),
        ]
    }

    fn menu(text: &str, open: MenuOpen) -> SearchMenu {
        menu_with(&world(), &[], None, text, open)
    }

    fn menu_with(
        items: &[JumpItem],
        searches: &[&str],
        current: Option<&JumpItem>,
        text: &str,
        open: MenuOpen,
    ) -> SearchMenu {
        let s: Vec<String> = searches.iter().map(|s| s.to_string()).collect();
        search_menu(
            items,
            &["C4".to_string()],
            &s,
            current,
            text,
            text.len(),
            open,
        )
    }

    fn labels(m: &SearchMenu) -> Vec<String> {
        m.rows().map(|r| format!("{}{}", r.pre, r.label)).collect()
    }

    fn headings(m: &SearchMenu) -> Vec<&'static str> {
        m.items
            .iter()
            .filter_map(|i| match i {
                MenuItem::Heading(h) => Some(*h),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn empty_field_shows_searches_conversations_and_modifiers() {
        let m = menu_with(&world(), &["a", "b", "c", "d"], None, "  ", MenuOpen::Click);
        assert_eq!(
            headings(&m),
            [
                "Recent searches",
                "Recent conversations",
                "Narrow your search"
            ]
        );
        let l = labels(&m);
        assert_eq!(&l[..3], ["a", "b", "c"], "three searches, newest first");
        assert_eq!(l[3], "design", "the opened conversation first");
        assert_eq!(
            &l[l.len() - 5..],
            ["in:", "from:", "before:", "after:", "has:"]
        );
        let rows: Vec<_> = m.rows().collect();
        assert_eq!(rows[0].action, MenuAction::Search("a".into()));
        assert_eq!(rows[3].action, MenuAction::Open("C4".into()));
        assert!(matches!(rows[l.len() - 1].action, MenuAction::Complete(_)));
        // No searches, no heading for them.
        let none = menu("", MenuOpen::Click);
        assert_eq!(headings(&none)[0], "Recent conversations");
    }

    #[test]
    fn typed_text_gives_search_rows_then_people_channels_groups() {
        let w = world();
        let here = w[2].clone();
        let m = menu_with(&w, &[], Some(&here), "gr", MenuOpen::Click);
        let l = labels(&m);
        assert_eq!(l[0], "Show results for: gr");
        assert_eq!(l[1], "Show results in this channel for: gr");
        let rows: Vec<_> = m.rows().collect();
        assert_eq!(rows[0].action, MenuAction::Search("gr".into()));
        assert_eq!(
            rows[1].action,
            MenuAction::SearchInConversation("in:#grafana-alerts gr".into())
        );
        assert_eq!(rows[0].hits, (18..20).collect::<Vec<_>>());
        let kinds: Vec<u8> = rows[2..]
            .iter()
            .filter_map(|r| match &r.lead {
                MenuLead::Conversation(i) => Some(match i.kind {
                    JumpKind::Dm => 0,
                    JumpKind::GroupDm => 2,
                    _ => 1,
                }),
                _ => None,
            })
            .collect();
        let mut sorted = kinds.clone();
        sorted.sort();
        assert_eq!(kinds, sorted, "people, then channels, then groups");
        assert!(kinds.contains(&0) && kinds.contains(&1) && kinds.contains(&2));
        let greta = rows.iter().find(|r| r.label == "Greta").unwrap();
        assert_eq!(greta.tail, "Greta Lindqvist");
        assert_eq!(greta.hits, [0, 1]);
        let g = rows.iter().find(|r| r.label == "Greta, Grigor").unwrap();
        assert_eq!(g.tail, "17 Apr");
        assert!(matches!(&g.lead, MenuLead::Conversation(i) if i.members == 3));
    }

    #[test]
    fn scoped_row_words_dm_and_is_left_out_without_a_usable_scope() {
        let w = world();
        let dm = w[1].clone();
        let m = menu_with(&w, &[], Some(&dm), "x", MenuOpen::Click);
        assert_eq!(labels(&m)[1], "Show results in this conversation for: x");
        assert_eq!(
            m.rows().nth(1).unwrap().action,
            MenuAction::SearchInConversation("in:@Greta x".into())
        );
        let none = menu_with(&w, &[], None, "x", MenuOpen::Click);
        assert_eq!(labels(&none), ["Show results for: x"]);
        // A group DM has no `in:` filter, so a scoped row would only repeat the first.
        let g = w[3].clone();
        let m = menu_with(&w, &[], Some(&g), "x", MenuOpen::Click);
        assert_eq!(labels(&m), ["Show results for: x"]);
    }

    #[test]
    fn text_goes_to_search_as_typed_and_filters_give_completions() {
        let m = menu("from:@gr hello", MenuOpen::Click);
        // The caret is at the end: the word is "hello", not a filter.
        assert_eq!(
            m.rows().next().unwrap().action,
            MenuAction::Search("from:@gr hello".into())
        );
        let text = "x from:gr";
        let m = search_menu(&world(), &[], &[], None, text, text.len(), MenuOpen::Click);
        assert!(
            m.rows()
                .all(|r| matches!(r.action, MenuAction::Complete(_)))
        );
        let first = m.rows().next().unwrap();
        assert_eq!(
            (first.pre.as_str(), first.label.as_str()),
            ("from:@", "Greta")
        );
        assert_eq!(first.tail, "Greta Lindqvist");
        assert_eq!(first.hits, [0, 1]);
        let MenuAction::Complete(h) = &first.action else {
            panic!()
        };
        assert_eq!(h.insert, "x from:@Greta ");
        // `in:` offers channels and people.
        let m = menu("in:gr", MenuOpen::Click);
        let l = labels(&m);
        assert!(l.contains(&"in:#grafana-alerts".to_string()));
        assert!(l.contains(&"in:@Greta".to_string()));
        // `has:` values are not conversations.
        let m = menu("has:li", MenuOpen::Click);
        assert_eq!(labels(&m), ["has:link"]);
        assert!(matches!(
            m.rows().next().unwrap().lead,
            MenuLead::Modifier(MenuModifier::Has)
        ));
    }

    #[test]
    fn no_match_leaves_only_the_search_rows() {
        let w = world();
        let here = w[0].clone();
        let m = menu_with(&w, &[], Some(&here), "zzzz", MenuOpen::Shortcut);
        assert_eq!(m.rows().count(), 2);
        assert!(m.items.iter().all(|i| !matches!(i, MenuItem::Divider)));
        assert_eq!(m.selected, 0);
    }

    #[test]
    fn finds_what_the_jump_window_finds_in_its_order() {
        let many: Vec<JumpItem> = (0..14)
            .map(|i| item(&format!("C{i}"), &format!("team-{i:02}"), JumpKind::Channel))
            .collect();
        let jump: Vec<String> = jump_results("team", &many, &["C9".into()], JUMP_LIMIT)
            .into_iter()
            .map(|r| r.item.id)
            .collect();
        let m = search_menu(&many, &["C9".into()], &[], None, "team", 4, MenuOpen::Click);
        let got: Vec<String> = m
            .rows()
            .filter_map(|r| match &r.action {
                MenuAction::Open(id) => Some(id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(got, jump);
        assert_eq!(got[0], "C9", "a recent one breaks the tie");
    }

    #[test]
    fn preselection_by_how_it_opened() {
        // Typed, shortcut: the best match, here a channel listed below the people.
        let m = menu("gr", MenuOpen::Shortcut);
        let sel = m.rows().nth(m.selected).unwrap();
        assert_eq!(sel.action, MenuAction::Open("C1".into()));
        let person = m.rows().position(|r| r.label == "Greta").unwrap();
        assert!(m.selected > person);
        // The same by click: the first row.
        assert_eq!(menu("gr", MenuOpen::Click).selected, 0);
        // Empty field: the first recent conversation by shortcut, the first row by click.
        let m = menu_with(&world(), &["old"], None, "", MenuOpen::Shortcut);
        let sel = m.rows().nth(m.selected).unwrap();
        assert_eq!(sel.action, MenuAction::Open("C4".into()));
        assert_eq!(m.selected, 1);
        assert_eq!(
            menu_with(&world(), &["old"], None, "", MenuOpen::Click).selected,
            0
        );
        // Completions have no conversation to open: the first row.
        assert_eq!(menu("from:gr", MenuOpen::Shortcut).selected, 0);
        // Nothing to open: the first row.
        assert_eq!(
            menu_with(&[], &[], None, "", MenuOpen::Shortcut).selected,
            0
        );
    }

    #[test]
    fn accents_and_case_match_with_char_positions() {
        let items = vec![
            person("D1", "\u{c9}loise \u{dc}nal", "\u{c9}loise \u{dc}nal"),
            item("C1", "caf\u{e9}-team", JumpKind::Channel),
        ];
        for q in ["\u{e9}lo", "\u{c9}LO", "\u{c9}lo"] {
            let m = menu_with(&items, &[], None, q, MenuOpen::Click);
            let r = m
                .rows()
                .find(|r| r.label == "\u{c9}loise \u{dc}nal")
                .unwrap();
            assert_eq!(r.hits, [0, 1, 2], "{q}");
        }
        let m = menu_with(&items, &[], None, "CAF\u{c9}", MenuOpen::Click);
        let r = m.rows().find(|r| r.label == "caf\u{e9}-team").unwrap();
        assert_eq!(r.hits, [0, 1, 2, 3]);
        // A completion's letters are chars too.
        let m = menu_with(&items, &[], None, "from:\u{dc}n", MenuOpen::Click);
        assert_eq!(m.rows().next().unwrap().hits, [7, 8]);
    }

    #[test]
    fn the_empty_menu_lists_four_recent_conversations() {
        let many: Vec<JumpItem> = (0..12)
            .map(|i| item(&format!("C{i}"), &format!("team-{i:02}"), JumpKind::Channel))
            .collect();
        let recents: Vec<String> = (0..12).map(|i| format!("C{i}")).collect();
        let seen: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let m = search_menu(&many, &recents, &seen, None, "", 0, MenuOpen::Click);
        let opens = m
            .rows()
            .filter(|r| matches!(r.action, MenuAction::Open(_)))
            .count();
        assert_eq!(opens, 4);
        // Three searches, four conversations, five modifiers: the rows the mockup shows.
        assert_eq!(m.rows().count(), 3 + 4 + 5);
    }

    #[test]
    fn a_name_equal_to_the_real_name_shows_once() {
        let items = vec![
            person("D1", "Ada", "Ada"),
            person("D2", "Greta", "Greta Lindqvist"),
        ];
        let m = menu_with(&items, &[], None, "", MenuOpen::Click);
        let ada = m.rows().find(|r| r.label == "Ada").unwrap();
        assert_eq!(ada.tail, "");
        let greta = m.rows().find(|r| r.label == "Greta").unwrap();
        assert_eq!(greta.tail, "Greta Lindqvist");
        let m = menu_with(&items, &[], None, "from:ad", MenuOpen::Click);
        let ada = m.rows().find(|r| r.label == "Ada").unwrap();
        assert_eq!(ada.tail, "");
    }

    #[test]
    fn a_filter_in_the_text_makes_enter_search_not_jump() {
        // Without a filter the shortcut preselects the best conversation.
        let m = menu("gr", MenuOpen::Shortcut);
        assert!(matches!(
            m.rows().nth(m.selected).unwrap().action,
            MenuAction::Open(_)
        ));
        for text in [
            "from:@Greta gr",
            "in:#growth gr",
            "has:link gr",
            "-from:@Greta gr",
        ] {
            let m = menu(text, MenuOpen::Shortcut);
            assert_eq!(m.selected, 0, "{text}");
            assert_eq!(
                m.rows().next().unwrap().action,
                MenuAction::Search(text.into()),
                "{text}"
            );
        }
        // A bare modifier is no filter yet.
        let m = menu("from: gr", MenuOpen::Shortcut);
        assert!(matches!(
            m.rows().nth(m.selected).unwrap().action,
            MenuAction::Open(_)
        ));
    }

    #[test]
    fn a_quoted_name_stays_one_word_for_the_hints() {
        let mut items = world();
        items.push(person("D3", "Grace Hopper", "Grace Hopper"));
        let text = "from:@\"Grace H";
        let m = search_menu(&items, &[], &[], None, text, text.len(), MenuOpen::Click);
        let first = m.rows().next().unwrap();
        assert_eq!(first.label, "Grace Hopper");
        let MenuAction::Complete(h) = &first.action else {
            panic!("{first:?}")
        };
        assert_eq!(h.insert, "from:@\"Grace Hopper\" ");
    }

    #[test]
    fn a_name_typed_in_full_puts_the_search_first() {
        let mut items = world();
        items.push(person("D3", "Greta Berg", ""));
        items.push(person("D4", "Gretal", ""));
        items.push(item("C5", "growth-eu", JumpKind::Channel));
        let first = |text: &str| {
            let m = menu_with(&items, &[], None, text, MenuOpen::Shortcut);
            assert_eq!(m.selected, 0, "{text}");
            m.rows().next().unwrap().action.clone()
        };
        for text in [
            "from:@Greta",
            "from:greta",
            "-from:@Greta",
            "x from:@\"Greta Berg\"",
            "in:#growth",
            "in:growth",
            "in:@Greta",
            "has:link",
        ] {
            assert_eq!(first(text), MenuAction::Search(text.into()), "{text}");
        }
        // The longer names stay on offer under it.
        let m = menu_with(&items, &[], None, "from:@Greta", MenuOpen::Click);
        assert!(labels(&m).contains(&"from:@Gretal".to_string()));
        for text in ["from:@Gret", "in:#grow", "in:@Gret", "has:li"] {
            let m = menu_with(&items, &[], None, text, MenuOpen::Click);
            assert!(
                m.rows()
                    .all(|r| matches!(r.action, MenuAction::Complete(_))),
                "{text}"
            );
        }
    }
}
