use super::edit::filter_tokens;
use super::*;
use slack_store::{ConversationKind, UserRecord};

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

fn today() -> NaiveDate {
    d(2026, 12, 24)
}

fn users() -> Users {
    let mut users = Users::default();
    for (id, name, shown) in [
        ("U1", "ana", "Ana"),
        ("U2", "ben", "Ben"),
        ("U3", "alee", "Ann Lee"),
    ] {
        users.insert(
            id.into(),
            UserRecord {
                id: id.into(),
                name: name.into(),
                display_name: shown.into(),
                ..UserRecord::default()
            },
        );
    }
    users
}

fn chips_of(query: &str, tab: SearchTab, today: NaiveDate) -> Vec<FilterChip> {
    let users = users();
    let convs = [ConversationRecord {
        id: "D1".into(),
        name: String::new(),
        kind: ConversationKind::Im,
        is_private: true,
        unread: false,
        mentions: 0,
        latest_ts: None,
        dm_peer: Some("U1".into()),
        mpim_members: Vec::new(),
        last_read: None,
    }];
    let known = Known {
        users: &users,
        convs: &convs,
        form: NameForm::default(),
        me: Some("U2"),
        cached: &[],
        pins: None,
    };
    chips(query, tab, false, &known, today)
}

/// The value of the `kind` chip on Messages.
fn value(query: &str, kind: FilterKind) -> Option<String> {
    let chips = chips_of(query, SearchTab::Messages, today());
    let chip = chips.into_iter().find(|c| c.kind == kind).unwrap();
    assert_eq!(chip.active, chip.value.is_some());
    chip.value
}

fn edit(query: &str, e: FilterEdit) -> String {
    set_filter(query, e, today())
}

#[test]
fn chips_show_typed_modifiers() {
    use FilterKind::{Date, From, Has, In};
    for (query, kind, want) in [
        ("from:@ana x", From, Some("Ana")),
        ("from:U2", From, Some("Ben")),
        ("from:\"Ann Lee\"", From, Some("Ann Lee")),
        ("from:@\"ann lee\"", From, Some("Ann Lee")),
        ("from:alee", From, Some("Ann Lee")),
        ("from:me", From, Some("Me")),
        ("from:@ana from:@ben", From, Some("Ana, Ben")),
        ("from:@ana from:@ben from:zed", From, Some("Ana, Ben, zed")),
        ("from:Zed", From, Some("Zed")),
        ("-from:@ana", From, Some("Not Ana")),
        ("-from:@ana from:@ben", From, Some("Ben")),
        ("\"from:@ana\" -\"in:#x\"", From, None),
        ("from: x", From, None),
        ("in:#general in:@ana", In, Some("#general, Ana")),
        ("in:@U1", In, Some("Ana")),
        ("-in:#general", In, Some("Not #general")),
        ("on:today", Date, Some("Today")),
        ("on:2026-12-23", Date, Some("Yesterday")),
        ("on:2026-12-01", Date, Some("On Dec 1")),
        ("before:2025-03-04", Date, Some("Before Mar 4, 2025")),
        ("after:2026-12-17", Date, Some("Last 7 days")),
        ("after:2026-12-16", Date, Some("After Dec 16")),
        (
            "after:2026-12-16 before:2026-12-21",
            Date,
            Some("Dec 17 to Dec 20"),
        ),
        ("before:2026-12-19 after:2026-12-17", Date, Some("Dec 18")),
        (
            "after:2026-12-17 before:2026-12-18",
            Date,
            Some("After Dec 17, before Dec 18"),
        ),
        ("during:2025", Date, Some("2025")),
        ("during:march", Date, Some("March 2026")),
        ("-before:2026-12-01", Date, None),
        (
            "has:link is:thread has::eyes:",
            Has,
            Some("Link, In a thread, :eyes:"),
        ),
    ] {
        assert_eq!(value(query, kind).as_deref(), want, "{query}");
    }
    let kinds = |query, tab| -> Vec<FilterKind> {
        let chips = chips_of(query, tab, today());
        chips.iter().map(|c| c.kind).collect()
    };
    assert_eq!(kinds("x", SearchTab::Messages), [From, In, Date, Has]);
    assert_eq!(kinds("x", SearchTab::Files), [From, In, Date]);
    assert_eq!(kinds("has:pin", SearchTab::Files), [From, In, Date, Has]);
    assert_eq!(kinds("x", SearchTab::Channels), [FilterKind::OnlyMine]);
    assert_eq!(kinds("x", SearchTab::People), []);
}

#[test]
fn edits_keep_every_other_byte() {
    let query = "  a  \"from:q  r\" -from:@ben  from:@ana -in:#x foo:bar from: z ";
    let pick = FilterEdit::Pick(FilterKind::From, "from:@alee".into(), vec![]);
    assert_eq!(
        edit(query, pick),
        "  a  \"from:q  r\" -from:@ben  from:@alee -in:#x foo:bar from: z "
    );
    assert_eq!(
        edit(query, FilterEdit::Clear(FilterKind::From)),
        "  a  \"from:q  r\"  -in:#x foo:bar from: z "
    );
    assert_eq!(
        edit(query, FilterEdit::ClearAll),
        "  a  \"from:q  r\"  foo:bar from: z "
    );
    assert_eq!(edit("from:@ana  x", FilterEdit::ClearAll), " x");
    assert_eq!(edit("from:@ana has:pin", FilterEdit::ClearAll), "");
    let pick = FilterEdit::Pick(FilterKind::In, "in:#dev".into(), vec![]);
    assert_eq!(edit("x  y ", pick.clone()), "x  y in:#dev");
    assert_eq!(edit("", pick), "in:#dev");
}

#[test]
fn pick_replaces_and_remove_drops_one() {
    let query = "from:@ana ship from:@ben";
    let pick = FilterEdit::Pick(FilterKind::From, "from:@alee".into(), vec![]);
    assert_eq!(edit(query, pick), "from:@alee ship");
    let remove = |n: &str| FilterEdit::Remove(FilterKind::From, vec![n.into()]);
    assert_eq!(edit(query, remove("Ana")), "ship from:@ben");
    assert_eq!(edit(query, remove("ben")), "from:@ana ship");
    // A negation before the picked place keeps its place; only the named one goes.
    let ana = vec!["ana".into()];
    let pick = FilterEdit::Pick(FilterKind::From, "from:@ana".into(), ana);
    assert_eq!(
        edit("-from:ana -from:ben x from:@zed", pick),
        "-from:ben x from:@ana"
    );
}

#[test]
fn date_choices_round_trip() {
    // Over a month and a year edge.
    let now = d(2027, 1, 3);
    for (choice, query, label) in [
        (DateChoice::Today, "x on:2027-01-03", "Today"),
        (DateChoice::Yesterday, "x on:2027-01-02", "Yesterday"),
        (DateChoice::LastDays(7), "x after:2026-12-27", "Last 7 days"),
        (
            DateChoice::LastDays(30),
            "x after:2026-12-04",
            "Last 30 days",
        ),
        (
            DateChoice::LastDays(90),
            "x after:2026-10-05",
            "Last 3 months",
        ),
        (
            DateChoice::On(d(2026, 12, 31)),
            "x on:2026-12-31",
            "On Dec 31, 2026",
        ),
        (
            DateChoice::Before(d(2027, 1, 2)),
            "x before:2027-01-02",
            "Before Jan 2",
        ),
        (
            DateChoice::After(d(2026, 12, 1)),
            "x after:2026-12-01",
            "After Dec 1, 2026",
        ),
    ] {
        let set = set_filter("x during:march", FilterEdit::Date(choice), now);
        assert_eq!(set, query);
        let chips = chips_of(&set, SearchTab::Messages, now);
        let date = chips.iter().find(|c| c.kind == FilterKind::Date).unwrap();
        assert_eq!(date.value.as_deref(), Some(label));
        let checked: Vec<_> = date.choices.iter().filter(|c| c.checked).collect();
        let preset = !matches!(
            choice,
            DateChoice::On(_) | DateChoice::Before(_) | DateChoice::After(_)
        );
        assert_eq!(checked.len(), usize::from(preset), "{label}");
        assert!(checked.iter().all(|c| c.label == label));
        assert_eq!(
            set_filter(&set, FilterEdit::Date(DateChoice::Any), now),
            "x"
        );
    }
}

#[test]
fn has_is_set_on_or_off() {
    for (kind, _) in HasKind::ALL {
        let on = edit("x", FilterEdit::SetHas(kind, true));
        assert_eq!(on, format!("x {}", kind.token()));
        assert_eq!(filter_tokens(&on)[0].filter, kind.filter());
        assert_eq!(edit(&on, FilterEdit::SetHas(kind, true)), on);
        assert_eq!(edit(&on, FilterEdit::SetHas(kind, false)), "x");
        assert_eq!(edit("x", FilterEdit::SetHas(kind, false)), "x");
    }
    let two = "HAS:Link x has:pin";
    let off = FilterEdit::SetHas(HasKind::Link, false);
    assert_eq!(edit(two, off), "x has:pin");
    assert_eq!(edit(two, FilterEdit::Clear(FilterKind::Has)), "x");
}

#[test]
fn append_after_an_unclosed_quote() {
    let pin = FilterEdit::SetHas(HasKind::Pin, true);
    assert_eq!(edit("a \"b c", pin.clone()), "a has:pin \"b c");
    assert_eq!(edit("\"b c", pin.clone()), "has:pin \"b c");
    let off = FilterEdit::SetHas(HasKind::Pin, false);
    assert_eq!(edit(&edit("a \"b c", pin), off), "a \"b c");
}

#[test]
fn the_calendar_offers_nothing_past_the_choice() {
    let yesterday = d(2026, 12, 23);
    assert_eq!(DateChoice::After(today()).latest_day(today()), yesterday);
    assert_eq!(DateChoice::On(today()).latest_day(today()), today());
    assert_eq!(DateChoice::Before(today()).latest_day(today()), today());
}

#[test]
fn edit_then_parse_gives_the_same_api_query_as_typed() {
    let api = |q: &str| {
        let users = users();
        crate::search::api_query(&parse_at(q, today()), &|n| users.find_by_name(n))
    };
    let from = FilterEdit::Pick(FilterKind::From, "from:@\"Ann Lee\"".into(), vec![]);
    let edited = edit(&edit("ship", from), FilterEdit::Date(DateChoice::Today));
    assert_eq!(edited, "ship from:@\"Ann Lee\" on:2026-12-24");
    assert_eq!(api(&edited), api("from:\"Ann Lee\" on:today ship"));
    assert_eq!(api(&edited), "from:<@U3> on:2026-12-24 ship");
}

#[test]
fn a_chip_change_keeps_with_and_is() {
    let query = "with:@\"Ann Lee\" is:saved is:thread during:\"this week\" x";
    assert_eq!(
        edit(query, FilterEdit::Date(DateChoice::Today)),
        "with:@\"Ann Lee\" is:saved is:thread on:2026-12-24 x"
    );
    assert_eq!(
        edit(query, FilterEdit::Date(DateChoice::Any)),
        "with:@\"Ann Lee\" is:saved is:thread x"
    );
    assert_eq!(
        edit(query, FilterEdit::SetHas(HasKind::Saved, false)),
        "with:@\"Ann Lee\" is:thread during:\"this week\" x"
    );
    assert_eq!(
        edit("x", FilterEdit::SetHas(HasKind::Saved, true)),
        "x is:saved"
    );
    assert_eq!(edit(query, FilterEdit::ClearAll), "x");
}

#[test]
fn chips_read_the_new_values() {
    use FilterKind::{Date, Has};
    for (query, want) in [
        ("during:\"this week\"", "Dec 21 to Dec 27"),
        ("during:\"last week\"", "Dec 14 to Dec 20"),
        ("during:\"last month\"", "November 2026"),
        ("during:\"this year\"", "2026"),
        ("on:today", "Today"),
    ] {
        assert_eq!(value(query, Date).as_deref(), Some(want), "{query}");
    }
    assert_eq!(value("is:saved", Has).as_deref(), Some("Saved"));
    assert_eq!(value("with:@ana", Has), None);
}

/// `with:` has no chip and still narrows, so "Clear filters" is offered.
#[test]
fn a_search_with_only_with_is_filtered() {
    let view = |query: &str, tab| crate::search_tabs::SearchView {
        query: query.into(),
        tab,
        chips: chips_of(query, tab, today()),
        ..Default::default()
    };
    assert!(view("launch with:@Ann", SearchTab::Messages).filtered());
    assert!(view("launch with:@Ann", SearchTab::Files).filtered());
    assert!(!view("launch with:@Ann", SearchTab::People).filtered());
    assert!(!view("launch -with:@Ann", SearchTab::Messages).filtered());
    assert!(!view("launch", SearchTab::Messages).filtered());
    assert!(view("has:link", SearchTab::Messages).filtered());
}
