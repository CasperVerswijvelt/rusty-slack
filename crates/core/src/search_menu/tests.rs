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
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
    super::search_menu(
        items, recents, searches, current, text, caret, open, &known, today,
    )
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
        &l[l.len() - 9..],
        [
            "in:", "from:", "before:", "after:", "has:", "with:", "is:", "on:", "during:"
        ]
    );
    // The menu is as tall as with the usual modifiers: the four others scroll into view.
    assert_eq!(m.in_view, Some(m.items.len() - 4));
    assert_eq!(menu("gr", MenuOpen::Click).in_view, None);
    assert_eq!(menu("is:", MenuOpen::Click).in_view, None);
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
    // Three searches, four conversations, nine modifiers.
    assert_eq!(m.rows().count(), 3 + 4 + 9);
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

#[test]
fn enter_searches_a_complete_or_hand_typed_value() {
    for text in [
        "on:today",
        "is:saved",
        "during:\"this week\"",
        "with:@Greta",
        "on:2026-1",
        "on:2026-12-24",
        "before:2026",
        "during:augu",
    ] {
        let m = menu(text, MenuOpen::Shortcut);
        assert_eq!(m.selected, 0, "{text}");
        let first = m.rows().next().unwrap();
        assert_eq!(first.action, MenuAction::Search(text.into()), "{text}");
    }
}

#[test]
fn value_rows_have_their_own_icons() {
    let lead = |text: &str| {
        menu(text, MenuOpen::Click)
            .rows()
            .next()
            .unwrap()
            .lead
            .clone()
    };
    let m = MenuLead::Modifier;
    assert_eq!(lead("wit"), MenuLead::Search);
    assert_eq!(lead("is:"), m(MenuModifier::Thread));
    assert_eq!(lead("is:sa"), m(MenuModifier::Saved));
    assert_eq!(lead("on:"), m(MenuModifier::Date));
    assert_eq!(lead("during:"), m(MenuModifier::Date));
    assert!(matches!(lead("with:gr"), MenuLead::Conversation(_)));
    let all = menu("", MenuOpen::Click);
    let of = |label: &str| all.rows().find(|r| r.label == label).unwrap().lead.clone();
    assert_eq!(of("with:"), m(MenuModifier::With));
    assert_eq!(of("is:"), m(MenuModifier::Thread));
}
