use super::*;

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}
fn word(t: &str, negate: bool) -> Term {
    Term::Word {
        text: t.into(),
        negate,
    }
}
fn q(s: &str) -> SearchQuery {
    parse_at(s, d(2026, 5, 10))
}

#[test]
fn parse_modifiers_and_terms() {
    let r = q("hello in:#general from:@ann has:link is:thread world");
    assert_eq!(r.terms, vec![word("hello", false), word("world", false)]);
    assert_eq!(
        r.filters,
        vec![
            Filter::In {
                name: "general".into(),
                negate: false
            },
            Filter::From {
                name: "ann".into(),
                negate: false
            },
            Filter::Has("link".into()),
            Filter::IsThread,
        ]
    );
    let r = q("-in:#random -from:\"Ann Lee\" -before:2024-01-01");
    assert_eq!(
        r.filters,
        vec![
            Filter::In {
                name: "random".into(),
                negate: true
            },
            Filter::From {
                name: "Ann Lee".into(),
                negate: true
            },
        ]
    );
    assert_eq!(r.terms, vec![word("before:2024-01-01", true)]);
}

#[test]
fn parse_quoted_phrase_and_negation() {
    let r = q("\"hello world\" -spam -\"bad phrase\" ok");
    assert_eq!(
        r.terms,
        vec![
            Term::Phrase {
                text: "hello world".into(),
                negate: false
            },
            word("spam", true),
            Term::Phrase {
                text: "bad phrase".into(),
                negate: true
            },
            word("ok", false),
        ]
    );
    assert_eq!(q("-").terms, vec![word("-", false)]);
}

#[test]
fn parse_dates_and_during() {
    let r = q("before:2024-03-01 after:yesterday on:today");
    assert_eq!(
        r.filters,
        vec![
            Filter::Before(d(2024, 3, 1)),
            Filter::After(d(2026, 5, 9)),
            Filter::On(d(2026, 5, 10)),
        ]
    );
    let during = |s: &str| match q(&format!("during:{s}")).filters.as_slice() {
        [Filter::During(r)] => Some((r.start, r.end)),
        _ => None,
    };
    assert_eq!(during("2024"), Some((d(2024, 1, 1), d(2025, 1, 1))));
    assert_eq!(during("2024-12"), Some((d(2024, 12, 1), d(2025, 1, 1))));
    assert_eq!(during("march"), Some((d(2026, 3, 1), d(2026, 4, 1))));
    assert_eq!(during("May"), Some((d(2026, 5, 1), d(2026, 6, 1))));
    assert_eq!(during("december"), Some((d(2025, 12, 1), d(2026, 1, 1))));
    assert_eq!(during("nonsense"), None);
}

#[test]
fn unknown_modifier_stays_word() {
    let r = q("foo:bar before:soon in: has: is:done");
    assert!(r.filters.is_empty());
    assert_eq!(
        r.terms,
        vec![
            word("foo:bar", false),
            word("before:soon", false),
            word("in:", false),
            word("has:", false),
            word("is:done", false),
        ]
    );
}

#[test]
fn api_query_resolves_from_to_user_id() {
    let resolve = |n: &str| (n == "ann").then(|| "U1".to_string());
    let r = q(
        "hi \"a b\" -x from:@ann -from:\"Bob B\" in:#dev during:2024-03 has:file is:thread on:2024-01-02",
    );
    assert_eq!(
        api_query(&r, &resolve),
        "from:<@U1> -from:\"Bob B\" in:#dev after:2024-02-29 before:2024-04-01 has:file is:thread on:2024-01-02 hi \"a b\" -x"
    );
    assert_eq!(api_query(&q("from:@zed"), &resolve), "from:@zed");
}

#[test]
fn in_at_name_targets_a_dm() {
    let resolve = |n: &str| (n == "ann").then(|| "U1".to_string());
    let r = q("in:@ann -in:@zed in:#dev");
    assert_eq!(
        r.filters[0],
        Filter::In {
            name: "@ann".into(),
            negate: false
        }
    );
    assert_eq!(api_query(&r, &resolve), "in:<@U1> -in:@zed in:#dev");
    let base = LocalMsg {
        text: "x",
        channel_name: "D1",
        dm_partner: Some("Ann"),
        author_name: "Ann",
        author_id: "U1",
        ts: "1709335800.000100",
        in_thread: false,
        has_reaction: false,
        has_file: false,
        has_link: false,
        pinned: false,
        saved: false,
        with: &[],
    };
    let tz = chrono_tz::Europe::Brussels;
    assert!(matches_local(&q("in:@ann"), &base, tz));
    assert!(!matches_local(&q("in:@bob"), &base, tz));
    assert!(matches_local(&q("-in:@bob"), &base, tz));
    assert!(!matches_local(&q("in:#ann"), &base, tz));
}

#[test]
fn quoted_name_after_sigil() {
    let r = q("in:@\"Ann Lee\" -from:@\"Bob B\" x");
    assert_eq!(
        r.filters,
        vec![
            Filter::In {
                name: "@Ann Lee".into(),
                negate: false
            },
            Filter::From {
                name: "Bob B".into(),
                negate: true
            },
        ]
    );
    let resolve = |n: &str| (n == "Ann Lee").then(|| "U1".to_string());
    assert_eq!(api_query(&r, &resolve), "in:<@U1> -from:\"Bob B\" x");
    assert_eq!(
        api_query(&r, &|_| None),
        "in:@\"Ann Lee\" -from:\"Bob B\" x"
    );
}

#[test]
fn unknown_modifier_keeps_quoted_value() {
    let r = q("label:\"a b\" -foo:\"x y\"");
    assert_eq!(
        r.terms,
        vec![word("label:\"a b\"", false), word("foo:\"x y\"", true)]
    );
    assert_eq!(api_query(&r, &|_| None), "label:\"a b\" -foo:\"x y\"");
}

#[test]
fn highlight_strips_markers_into_ranges() {
    let (t, r) = highlight("a \u{E000}foo\u{E001} b \u{E000}é\u{E001}\u{E000}x");
    assert_eq!(t, "a foo b éx");
    assert_eq!(r, vec![2..5, 8..10]);
    assert_eq!(&t[r[0].clone()], "foo");
    assert_eq!(highlight("plain"), ("plain".into(), vec![]));
}

#[test]
fn matches_local_applies_each_filter() {
    let tz = chrono_tz::Europe::Brussels;
    // 2024-03-01 23:30 UTC is 00:30 on 03-02 in Brussels.
    let ts = "1709335800.000100";
    let base = LocalMsg {
        text: "Deploy the Thing",
        channel_name: "dev",
        dm_partner: None,
        author_name: "Ann",
        author_id: "U1",
        ts,
        in_thread: true,
        has_reaction: true,
        has_file: false,
        has_link: false,
        pinned: false,
        saved: false,
        with: &[],
    };
    let ok = |s: &str| matches_local(&q(s), &base, tz);
    assert!(ok(""));
    assert!(ok("deploy \"the thing\" -nope"));
    assert!(!ok("deploy -thing"));
    assert!(!ok("\"thing deploy\""));
    assert!(ok("in:#DEV") && !ok("in:#ops") && ok("-in:#ops") && !ok("-in:#dev"));
    assert!(ok("from:@ann") && ok("from:U1") && !ok("from:@bob") && ok("-from:@bob"));
    assert!(ok("on:2024-03-02") && !ok("on:2024-03-01"));
    assert!(ok("before:2024-03-03") && !ok("before:2024-03-02"));
    assert!(ok("after:2024-03-01") && !ok("after:2024-03-02"));
    assert!(ok("during:2024-03") && !ok("during:2024-02"));
    assert!(ok("has:reaction") && !ok("has:file") && !ok("has:link") && !ok("has:pin"));
    assert!(ok("is:thread"));
    let plain = LocalMsg {
        in_thread: false,
        has_file: true,
        pinned: true,
        ..base
    };
    assert!(!matches_local(&q("is:thread"), &plain, tz));
    assert!(matches_local(&q("has:file has:pin"), &plain, tz));
}

/// What each typed modifier sends to `search.messages`.
#[test]
fn what_typed_modifiers_send() {
    let today = d(2026, 12, 24);
    let ann = |n: &str| (n == "Ann" || n == "Ann Lee").then(|| "U1".to_string());
    for (typed, sent) in [
        ("with:@Ann", "with:<@U1>"),
        ("with:@\"Ann Lee\"", "with:<@U1>"),
        ("with:@zed", "with:@zed"),
        ("with:\"Bob B\"", "with:\"Bob B\""),
        ("-with:@Ann", "-with:@Ann"),
        ("with:me", "with:@me"),
        ("is:thread", "is:thread"),
        ("is:\"thread\"", "is:thread"),
        ("is:saved", "is:saved"),
        ("on:today", "on:2026-12-24"),
        ("on:2026-12-24", "on:2026-12-24"),
        ("on:\"2026-12-24\"", "on:2026-12-24"),
        ("during:august", "after:2026-07-31 before:2026-09-01"),
        ("during:2026", "after:2025-12-31 before:2027-01-01"),
        ("during:\"this week\"", "after:2026-12-20 before:2026-12-28"),
        ("during:this week", "during:this week"),
        (
            "during:\"last month\"",
            "after:2026-10-31 before:2026-12-01",
        ),
    ] {
        assert_eq!(api_query(&parse_at(typed, today), &ann), sent, "{typed}");
    }
}

#[test]
fn during_reads_weeks_months_and_years() {
    // A Saturday, in the week that began last year.
    let today = d(2027, 1, 2);
    let range = |v: &str| {
        let q = parse_at(&format!("during:\"{v}\""), today);
        match q.filters.as_slice() {
            [Filter::During(r)] => (r.start, r.end),
            _ => panic!("{v}: {q:?}"),
        }
    };
    assert_eq!(range("this week"), (d(2026, 12, 28), d(2027, 1, 4)));
    assert_eq!(range("Last Week"), (d(2026, 12, 21), d(2026, 12, 28)));
    assert_eq!(range("this month"), (d(2027, 1, 1), d(2027, 2, 1)));
    assert_eq!(range("last month"), (d(2026, 12, 1), d(2027, 1, 1)));
    assert_eq!(range("this year"), (d(2027, 1, 1), d(2028, 1, 1)));
    assert_eq!(range("last year"), (d(2026, 1, 1), d(2027, 1, 1)));
}

#[test]
fn matches_local_applies_with_and_saved() {
    let tz = chrono_tz::Europe::Brussels;
    let with = ["U1".to_string(), "Ann".to_string()];
    let base = LocalMsg {
        text: "x",
        channel_name: "dev",
        dm_partner: None,
        author_name: "Bo",
        author_id: "U2",
        ts: "1709335800.000100",
        in_thread: true,
        has_reaction: false,
        has_file: false,
        has_link: false,
        pinned: false,
        saved: true,
        with: &with,
    };
    let q = |s: &str| parse_at(s, d(2026, 5, 10));
    let ok = |s: &str| matches_local(&q(s), &base, tz);
    assert!(ok("with:@ann") && ok("with:U1") && !ok("with:@bo"));
    assert!(ok("is:saved") && ok("is:saved is:thread"));
    let other = LocalMsg {
        saved: false,
        with: &[],
        ..base
    };
    assert!(!matches_local(&q("is:saved"), &other, tz));
    assert!(!matches_local(&q("with:@ann"), &other, tz));
}

#[test]
fn negated_with_and_dates_are_no_plain_words() {
    for typed in [
        "-with:@Ann",
        "-before:2024-01-01",
        "-after:today",
        "-on:today",
        "-during:march",
    ] {
        let query = q(&format!("launch {typed}"));
        assert_eq!(plain_words(&query), "launch", "{typed}");
    }
}
