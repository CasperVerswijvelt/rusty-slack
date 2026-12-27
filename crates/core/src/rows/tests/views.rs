//! Later and Activity rows (#33).

use super::*;

use crate::activity::{ActivityKind, Entry as FeedEntry, Feed};
use crate::saved::new_entry;
use crate::view::{MessageRow, build_row};
use crate::views::{ActivityFilter, LaterTab, ViewKind};
use std::sync::Arc;

const TZ: chrono_tz::Tz = chrono_tz::UTC;

pub(super) fn later_model(texts: &[&str]) -> Model {
    let mut m = Model {
        self_id: Some(ME.into()),
        convs: vec![conv(CH, "general")],
        ..Model::default()
    };
    for id in USERS {
        m.users.insert(id.into(), user(id, &format!("{id} name")));
    }
    let recs: Vec<_> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| rec(1_700_000_000 + i as i64 * 1000, "U1", t))
        .collect();
    let entries = recs
        .iter()
        .map(|r| new_entry(CH, &r.ts, 10, None))
        .collect();
    m.views.saved.set_all(LaterTab::InProgress, entries, false);
    for r in recs {
        m.views
            .saved
            .bodies
            .insert((r.channel.clone(), r.ts.clone()), r);
    }
    m.views.shown = Some(ViewKind::Later(LaterTab::InProgress));
    m
}

fn later(m: &mut Model) -> Vec<crate::saved::SavedItem> {
    m.views.touch();
    m.view_data(TZ).unwrap().later().unwrap().to_vec()
}

fn feed_entry(key: &str, msg: Option<MessageRecord>) -> FeedEntry {
    FeedEntry {
        item: slack_api::ActivityItem {
            key: key.into(),
            feed_ts: "1700000000.000000".into(),
            is_unread: true,
            item_type: "at_user".into(),
            kind: slack_api::ActivityKind::Mention,
            channel: Some(CH.into()),
            ts: msg.as_ref().map(|m| m.ts.clone()),
            thread_ts: None,
            author: Some("U1".into()),
            reaction: None,
            reactor: None,
            unread_replies: 0,
        },
        kind: ActivityKind::Mention,
        msg,
    }
}

pub(super) fn activity_model(texts: &[&str]) -> Model {
    let mut m = later_model(&[]);
    let entries = texts
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let r = rec(1_700_000_000 + i as i64 * 1000, "U1", t);
            feed_entry(&format!("k{i}"), Some(r))
        })
        .collect();
    let feed = Feed {
        entries,
        ..Feed::default()
    };
    m.views.activity.feeds.insert(ActivityFilter::All, feed);
    m.views.shown = Some(ViewKind::Activity(ActivityFilter::All));
    m
}

fn activity(m: &mut Model) -> Vec<crate::activity::ActivityItem> {
    m.views.touch();
    m.view_data(TZ).unwrap().activity().unwrap().items.clone()
}

type Row = Option<Arc<MessageRow>>;

fn same(a: &Row, b: &Row) -> bool {
    Arc::ptr_eq(a.as_ref().unwrap(), b.as_ref().unwrap())
}

#[test]
fn later_rows_are_shared_between_views() {
    let mut m = later_model(&["a", "b", "c"]);
    let (one, two) = (later(&mut m), later(&mut m));
    assert_eq!(one.len(), 3);
    for (a, b) in one.iter().zip(&two) {
        assert!(same(&a.message, &b.message), "{} rebuilt", a.ts);
    }
}

#[test]
fn later_row_rebuilds_when_its_message_changes() {
    let mut m = later_model(&["a", "b", "c"]);
    let before = later(&mut m);
    let ts = before[0].ts.clone();
    m.views
        .saved
        .bodies
        .get_mut(&(CH.to_string(), ts.clone()))
        .unwrap()
        .text = "edited".into();
    let after = later(&mut m);
    assert!(!same(&before[0].message, &after[0].message));
    assert_eq!(after[0].preview, "edited");
    for (b, a) in before.iter().zip(&after).skip(1) {
        assert!(same(&b.message, &a.message), "{} rebuilt", b.ts);
    }
    // An entry no longer listed leaves the cache.
    m.views.saved.put(CH, &ts, Default::default());
    later(&mut m);
    assert_eq!(m.views.saved.rows.len(), 2);
}

#[test]
fn activity_rows_rebuild_when_row_key_changes() {
    let mut m = activity_model(&["a", "b"]);
    let one = activity(&mut m);
    let two = activity(&mut m);
    for (a, b) in one.iter().zip(&two) {
        assert!(same(&a.message, &b.message));
    }
    // A name change is part of the key: every row is built again.
    m.users.insert("U1".into(), user("U1", "Renamed"));
    let three = activity(&mut m);
    for (a, b) in two.iter().zip(&three) {
        assert!(!same(&a.message, &b.message));
    }
    assert_eq!(three[0].message.as_ref().unwrap().author, "Renamed");
}

#[test]
fn cached_view_rows_match_full_rebuild() {
    let mut rng = Rng(0xC0FF_EE11);
    let mut m = activity_model(&["a", "b", "c", "d"]);
    m.views.saved = std::mem::take(&mut later_model(&["a", "b", "c", "d"]).views.saved);
    for i in 0..200 {
        match rng.below(5) {
            0 => {
                let feed = m
                    .views
                    .activity
                    .feeds
                    .get_mut(&ActivityFilter::All)
                    .unwrap();
                let n = rng.below(feed.entries.len());
                if let Some(r) = feed.entries[n].msg.as_mut() {
                    r.text = rng.pick(&TEXTS).into();
                }
            }
            1 => {
                let keys: Vec<_> = m.views.saved.bodies.keys().cloned().collect();
                let k = keys[rng.below(keys.len())].clone();
                m.views.saved.bodies.get_mut(&k).unwrap().text = rng.pick(&TEXTS).into();
            }
            2 => {
                let id = rng.pick(&USERS);
                m.users
                    .insert(id.into(), user(id, &format!("{id} {}", rng.below(4))));
            }
            3 => {
                let ts = format!("{}.000100", 1_700_000_000 + 1000 * rng.below(4) as i64);
                let on = rng.below(2) == 0;
                let saved = &mut m.views.saved;
                let to = saved.place_of(on.then(|| new_entry(CH, &ts, 10, None)));
                saved.put(CH, &ts, to);
            }
            _ => {}
        }
        let names = Names::new(
            &m.users,
            &m.convs,
            &m.groups,
            &m.emoji,
            m.self_id.as_deref(),
            Default::default(),
        );
        let ctx = RowContext {
            self_id: m.self_id.as_deref(),
            read_cursor: None,
            saved: Some(m.views.saved.open()),
            uses: None,
            texts: None,
            hidden_files: None,
        };
        let full = |r: &MessageRecord| Some(build_row(r, None, &names, TZ, ctx, false, None));
        let want_later: Vec<_> = m
            .views
            .saved
            .listed(LaterTab::InProgress)
            .iter()
            .map(|e| m.saved_body(&e.channel, &e.ts).and_then(full))
            .collect();
        let want_activity: Vec<_> = m.views.activity.feeds[&ActivityFilter::All]
            .entries
            .iter()
            .map(|e| e.msg.as_ref().and_then(full))
            .collect();
        let rows = |v: Vec<Row>| -> Vec<_> {
            v.iter()
                .map(|r| r.as_ref().map(|r| (**r).clone()))
                .collect()
        };
        m.views.shown = Some(ViewKind::Later(LaterTab::InProgress));
        let got_later = rows(later(&mut m).into_iter().map(|i| i.message).collect());
        m.views.shown = Some(ViewKind::Activity(ActivityFilter::All));
        let got_activity = rows(activity(&mut m).into_iter().map(|i| i.message).collect());
        assert_eq!(got_later, want_later, "later, step {i}");
        assert_eq!(got_activity, want_activity, "activity, step {i}");
    }
}
