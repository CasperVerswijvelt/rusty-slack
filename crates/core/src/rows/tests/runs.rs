//! Runs of join and leave lines.

use super::*;
use crate::mrkdwn::NameLookup;
use crate::rows::{Messages, RowKey, runs};
use crate::view::{MessageRow, SendState};
use std::sync::Arc;

const TITLE: &str = "#general";

struct Names;

impl NameLookup for Names {
    fn user(&self, id: &str) -> Option<String> {
        Some(id.to_string())
    }
    fn channel(&self, id: &str) -> Option<String> {
        Some(id.to_string())
    }
}

fn line(secs: i64, user: &str, subtype: &str) -> MessageRecord {
    MessageRecord {
        subtype: Some(subtype.into()),
        ..rec(secs, user, "has joined the channel")
    }
}

fn join(secs: i64, user: &str) -> MessageRecord {
    line(secs, user, "channel_join")
}

fn leave(secs: i64, user: &str) -> MessageRecord {
    line(secs, user, "channel_leave")
}

fn said(secs: i64) -> MessageRecord {
    rec(secs, "ada", "hello")
}

fn key() -> RowKey {
    RowKey {
        names: (0, 0),
        emoji: 0,
        groups: 0,
        self_id: Some(ME.into()),
        tz: chrono_tz::Tz::UTC,
        saved: 0,
        status: (0, 0),
        pins: 0,
        keywords: Vec::new(),
        display: 0,
        hidden_files: 0,
    }
}

fn publish(m: &mut Messages, cursor: Option<&str>) -> Vec<Arc<MessageRow>> {
    let ctx = RowContext {
        self_id: Some(ME),
        read_cursor: cursor,
        ..Default::default()
    };
    m.channel_rows(&[], &Names, key(), ctx, TITLE)
}

fn rows(recs: Vec<MessageRecord>) -> Vec<Arc<MessageRow>> {
    publish(&mut Messages::from(recs), None)
}

fn texts(rows: &[Arc<MessageRow>]) -> Vec<String> {
    let text = |r: &Arc<MessageRow>| r.run.as_ref().map(|run| run.text.clone());
    rows.iter().filter_map(text).collect()
}

fn joins(names: &[&str]) -> Vec<MessageRecord> {
    let at = |(i, n): (usize, &&str)| join(100 + i as i64, n);
    names.iter().enumerate().map(at).collect()
}

#[test]
fn a_run_is_one_sentence() {
    let one = rows(joins(&["ada"]));
    assert!(one[0].run.is_none() && one[0].author == "ada");
    let want = [
        (&["ada", "linus"][..], "ada and linus joined #general"),
        (
            &["ada", "linus", "grace"],
            "ada, linus and grace joined #general",
        ),
        (
            &["ada", "linus", "grace", "ken", "maggie"],
            "ada, linus and 3 others joined #general",
        ),
        (&["ada", "ada"], "ada joined #general"),
    ];
    for (names, text) in want {
        assert_eq!(texts(&rows(joins(names))), [text]);
    }
    let left = rows(vec![leave(100, "ada"), line(101, "linus", "group_leave")]);
    assert_eq!(texts(&left), ["ada and linus left #general"]);
}

#[test]
fn joins_and_leaves_count_each_person_once_by_the_last_thing_done() {
    let mixed = rows(vec![
        join(100, "ada"),
        join(101, "grace"),
        join(102, "linus"),
        leave(103, "grace"),
    ]);
    assert_eq!(texts(&mixed), ["ada and linus joined, grace left"]);
    let both = rows(vec![join(100, "ada"), leave(101, "ada")]);
    assert_eq!(texts(&both), ["ada joined and left"]);
    let back = rows(vec![leave(100, "ada"), join(101, "ada")]);
    assert_eq!(texts(&back), ["ada left and joined"]);
}

#[test]
fn the_full_names_are_capped() {
    let names: Vec<String> = (0..23).map(|i| format!("u{i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let row = rows(joins(&names)).remove(0);
    let run = row.run.as_ref().unwrap();
    assert!(
        run.names.ends_with("u19 and 3 others joined #general"),
        "{}",
        run.names
    );
    let today = chrono::NaiveDate::from_ymd_opt(1970, 1, 1).unwrap();
    assert_eq!(
        row.a11y_label(today),
        format!("{}, {}", run.names, row.time_label)
    );
}

#[test]
fn a_message_a_day_and_the_new_line_break_a_run() {
    let broken = rows(vec![
        join(100, "a"),
        join(101, "b"),
        said(102),
        join(103, "c"),
        join(104, "d"),
    ]);
    assert_eq!(broken.len(), 3);
    let day = rows(vec![
        join(100, "a"),
        join(101, "b"),
        join(90_000, "c"),
        join(90_001, "d"),
    ]);
    assert_eq!(
        texts(&day),
        ["a and b joined #general", "c and d joined #general"]
    );
    assert!(day[1].day.is_some());
    let mut m = Messages::from(joins(&["a", "b", "c", "d"]));
    let unread = publish(&mut m, Some("101.000100"));
    assert_eq!(unread.len(), 2);
    assert!(unread[1].new_divider && !unread[0].new_divider);
    assert_eq!(unread[1].oldest_ts(), "102.000100");
}

#[test]
fn a_line_something_was_done_with_stands_alone() {
    let with = |f: fn(&mut MessageRecord)| {
        let mut recs = joins(&["a", "b", "c"]);
        f(&mut recs[1]);
        rows(recs)
    };
    let reacted = with(|m| {
        m.reactions = vec![slack_store::ReactionRecord {
            name: "wave".into(),
            count: 1,
            users: vec!["U1".into()],
        }]
    });
    let replied = with(|m| m.reply_count = 1);
    let threaded = with(|m| m.thread_ts = Some(m.ts.clone()));
    let pinned = with(|m| m.pinned_to = vec![CH.into()]);
    for (what, got) in [
        ("reaction", reacted),
        ("reply", replied),
        ("thread", threaded),
        ("pin", pinned),
    ] {
        assert_eq!(got.len(), 3, "{what}");
    }
    // Saved marks and unsent messages: the row's own fields.
    let row = (*rows(joins(&["a"])).remove(0)).clone();
    for i in 0..2 {
        let mut other = row.clone();
        other.ts = "101.000100".into();
        other.day = None;
        match i {
            0 => other.saved = true,
            _ => other.send_state = SendState::Pending,
        }
        let pair = vec![Arc::new(row.clone()), Arc::new(other)];
        assert_eq!(runs::Runs::default().collapse(pair, TITLE).len(), 2);
    }
}

#[test]
fn every_hidden_ts_finds_the_row_and_the_keys_step_over_it() {
    use crate::view_rows::{day_neighbour, message_neighbours, page_neighbour};
    let got = rows(vec![
        said(99),
        join(100, "a"),
        join(101, "b"),
        join(102, "c"),
        said(103),
    ]);
    let run = &got[1];
    assert_eq!(run.ts, "102.000100");
    for ts in ["100.000100", "101.000100", "102.000100"] {
        assert!(run.holds(ts));
        let around = message_neighbours(&got, ts);
        assert_eq!(around, (Some("99.000100"), Some("103.000100")), "{ts}");
        assert_eq!(page_neighbour(&got, ts, 2, true), Some("103.000100"));
        assert_eq!(day_neighbour(&got, ts, false), Some("99.000100"));
    }
    assert_eq!(run.all_ts().count(), 3);
    assert_eq!(message_neighbours(&got, "103.000100").0, Some("102.000100"));
}

#[test]
fn a_message_after_a_run_shows_its_header() {
    let got = rows(vec![join(100, "ada"), join(101, "ada"), said(102)]);
    assert!(got[1].show_header);
}

#[test]
fn the_key_stays_as_the_run_grows_at_either_end() {
    let mut m = Messages::from(vec![said(1), join(100, "a")]);
    let single = publish(&mut m, None)[1].key().to_string();
    m.insert(m.len(), join(101, "b"));
    let live = publish(&mut m, None);
    assert_eq!(live[1].key(), single);
    m.insert(1, join(99, "c"));
    assert_eq!(publish(&mut m, None)[1].key(), single);
    // Unchanged, the row is the same one.
    let (a, b) = (publish(&mut m, None), publish(&mut m, None));
    assert!(Arc::ptr_eq(&a[1], &b[1]));
}

/// `rows` without the runs' keys, which depend on what was shown before.
fn unkeyed(rows: &[Arc<MessageRow>]) -> Vec<MessageRow> {
    let strip = |r: &Arc<MessageRow>| {
        let mut r = (**r).clone();
        if let Some(run) = &mut r.run {
            run.key.clear();
        }
        r
    };
    rows.iter().map(strip).collect()
}

#[test]
fn growing_at_the_end_or_the_top_gives_the_rows_of_a_full_build() {
    let names = ["a", "b", "c"];
    for seed in 1..60u64 {
        let mut rng = Rng(seed);
        let mut t = 100;
        let recs: Vec<MessageRecord> = (0..14)
            .map(|_| {
                t += GAPS[rng.below(GAPS.len())];
                let who = rng.pick(&names);
                match rng.below(4) {
                    0 => said(t),
                    1 => leave(t, who),
                    _ => join(t, who),
                }
            })
            .collect();
        let cursor = recs[rng.below(recs.len())].ts.clone();
        let full = |recs: &[MessageRecord]| {
            unkeyed(&publish(&mut Messages::from(recs.to_vec()), Some(&cursor)))
        };
        let mut end = Messages::default();
        for n in 0..recs.len() {
            end.insert(n, recs[n].clone());
            let got = publish(&mut end, Some(&cursor));
            assert_eq!(unkeyed(&got), full(&recs[..=n]), "seed {seed}, {n}");
        }
        let mut top = Messages::default();
        for n in (0..recs.len()).rev() {
            top.insert(0, recs[n].clone());
            let got = publish(&mut top, Some(&cursor));
            assert_eq!(unkeyed(&got), full(&recs[n..]), "seed {seed}, {n}");
        }
    }
}
