use super::*;

/// 14 December 2026, 16:30 UTC.
const NOW: i64 = 1_797_265_800;
const DAY: i64 = 86_400;

fn conv(id: &str, read_days: Option<i64>) -> ConversationRecord {
    let ts = |days: i64| format!("{}.000100", NOW - days * DAY);
    ConversationRecord {
        id: id.into(),
        name: id.to_lowercase(),
        kind: ConversationKind::Channel,
        is_private: false,
        unread: false,
        mentions: 0,
        latest_ts: read_days.map(ts),
        dm_peer: None,
        mpim_members: Vec::new(),
        last_read: read_days.map(ts),
    }
}

fn data(convs: &[ConversationRecord], muted: &str, opened_days: &[(&str, i64)]) -> CleanupData {
    let opened = opened_days
        .iter()
        .map(|&(id, days)| (id.to_string(), (NOW - days * DAY) * 1000))
        .collect();
    CleanupData::new(
        "T1".into(),
        convs,
        Some("GEN"),
        |id| id == muted,
        &opened,
        NOW,
        chrono_tz::UTC,
    )
}

fn ids(rows: &[CleanupRow]) -> Vec<(&str, bool)> {
    rows.iter().map(|r| (r.id.as_str(), r.unknown)).collect()
}

#[test]
fn lists_by_last_known_activity_and_sets_the_unknown_apart() {
    let mut zero = conv("ZERO", None);
    zero.last_read = Some("0000000000.000000".into());
    let mut dm = conv("DM", Some(400));
    dm.kind = ConversationKind::Im;
    let mut group = conv("GROUP", Some(400));
    group.kind = ConversationKind::Mpim;
    let convs = [
        conv("RECENT", Some(5)),
        conv("OLD", Some(200)),
        conv("OLDER", Some(300)),
        conv("VISITED", Some(200)),
        conv("NONE", None),
        conv("NONEVISITED", None),
        zero,
        conv("GEN", Some(400)),
        dm,
        group,
    ];
    let d = data(&convs, "", &[("VISITED", 3), ("NONEVISITED", 3)]);
    assert_eq!(
        ids(&d.rows(CleanupAge::Months3)),
        [
            ("OLDER", false),
            ("OLD", false),
            ("NONE", true),
            ("ZERO", true)
        ]
    );
    assert_eq!(
        ids(&d.rows(CleanupAge::Year)),
        [("NONE", true), ("ZERO", true)]
    );
}

#[test]
fn a_row_claims_no_more_than_is_known() {
    let quiet = conv("QUIET", Some(200));
    let mut busy = conv("BUSY", Some(200));
    busy.unread = true;
    let visited = conv("VISITED", Some(300));
    let d = data(&[quiet, busy, visited], "QUIET", &[("VISITED", 150)]);
    let rows = d.rows(CleanupAge::Months3);
    let detail = |id: &str| rows.iter().find(|r| r.id == id).unwrap().detail.clone();
    assert_eq!(
        detail("QUIET"),
        "Newest message you read: 28 May 2026 \u{b7} Nothing new since \u{b7} Muted"
    );
    assert_eq!(
        detail("BUSY"),
        "Newest message you read: 28 May 2026 \u{b7} Unread messages since"
    );
    assert!(detail("VISITED").contains("Opened here 17 July 2026"));
}

#[test]
fn a_confirm_warns_of_private_ones_and_skips_muted_ones_for_mute() {
    let mut secret = conv("SECRET", Some(200));
    secret.is_private = true;
    let d = data(&[secret, conv("LOUD", Some(100))], "LOUD", &[]);
    let rows = d.rows(CleanupAge::Months3);
    let mut picks = CleanupPicks::default();
    assert_eq!(d.confirm(&rows, &picks, CleanupAction::Leave), None);
    rows.iter().for_each(|r| picks.toggle(&r.id));

    let leave = d.confirm(&rows, &picks, CleanupAction::Leave).unwrap();
    assert_eq!(leave.title, "Leave 2 channels?");
    assert_eq!(leave.private.as_deref(), Some("Private: #secret"));
    let mute = d.confirm(&rows, &picks, CleanupAction::Mute).unwrap();
    assert_eq!(mute.private, None);
    assert_eq!(
        mute.command,
        Command::Cleanup(CleanupCommand::Apply {
            team: "T1".into(),
            action: CleanupAction::Mute,
            channels: vec!["SECRET".into()],
        })
    );
    // A shorter list drops what it no longer has.
    picks.keep_listed(&d.rows(CleanupAge::Months6));
    assert!(picks.contains("SECRET") && !picks.contains("LOUD"));
}

#[test]
fn a_long_list_of_names_is_cut() {
    let names: Vec<String> = (0..10).map(|i| format!("c{i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    assert!(named(&names).ends_with("#c7 and 2 more"));
    assert_eq!(named(&names[..2]), "#c0 and #c1");
}

#[test]
fn a_visit_outlives_the_recent_list() {
    let store = slack_store::Store::open_in_memory().unwrap();
    let day = |ago: i64| (NOW - ago * DAY) * 1000;
    store.touch_recent("OLD", day(10)).unwrap();
    for i in 0..60 {
        store.touch_recent(&format!("C{i}"), day(1) + i).unwrap();
    }
    let recents = store.recents().unwrap();
    assert_eq!(recents.len(), slack_store::MAX_RECENTS);
    assert_eq!(recents[0], "C59");
    let opened = store.recent_times().unwrap().into_iter().collect();
    let convs = [conv("OLD", Some(400))];
    let d = CleanupData::new(
        "T1".into(),
        &convs,
        None,
        |_| false,
        &opened,
        NOW,
        chrono_tz::UTC,
    );
    assert!(d.rows(CleanupAge::Days30).is_empty());
}
