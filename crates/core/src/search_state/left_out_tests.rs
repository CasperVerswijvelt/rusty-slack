use super::*;

fn excluded(ids: &[&str]) -> Excluded {
    let mut e = Excluded::default();
    e.set(ids.iter().map(|s| s.to_string()).collect());
    e
}

fn channel(id: &str, name: &str, member: bool) -> AcChannel {
    AcChannel {
        id: id.into(),
        name: name.into(),
        member,
        ..AcChannel::default()
    }
}

#[test]
fn in_naming_a_left_out_channel_shows_it_unless_negated() {
    let e = excluded(&["C1", "C2"]);
    let name = |id: &str| match id {
        "C1" => Some("Alerts".to_string()),
        _ => Some("deploys".to_string()),
    };
    assert_eq!(e.hidden_for("boom", name), ["C1", "C2"].into());
    assert_eq!(e.hidden_for("boom in:#alerts", name), ["C2"].into());
    assert_eq!(e.hidden_for("boom in:ALERTS", name), ["C2"].into());
    assert_eq!(e.hidden_for("boom -in:#alerts", name), ["C1", "C2"].into());
}

#[test]
fn a_file_is_hidden_only_when_every_known_place_is_left_out() {
    let file = |channels: &[&str], groups: &[&str], shared: &str| {
        let list = |l: &[&str]| l.iter().map(|s| s.to_string()).collect();
        Entry::from(slack_api::FileEntry {
            file: slack_api::File::default(),
            user: None,
            created: None,
            shares: vec![slack_api::FileShare {
                channel: shared.into(),
                ts: "1.0".into(),
                thread_ts: None,
            }],
            channels: list(channels),
            groups: list(groups),
            ims: vec![],
        })
    };
    let out: HashSet<&str> = ["C1", "G1"].into();
    assert!(hides_file(&out, &file(&["C1"], &["G1"], "C1")));
    assert!(!hides_file(&out, &file(&["C1", "C2"], &[], "C1")));
    assert!(!hides_file(&out, &file(&["C1"], &["G2"], "C1")));
    assert!(!hides_file(&out, &file(&["C1"], &[], "D1")), "a share only");
    let mut nowhere = file(&[], &[], "C1");
    nowhere.places.clear();
    assert!(!hides_file(&out, &nowhere), "no known place");
}

#[test]
fn matches_are_joined_channels_not_left_out_yet() {
    let channels = [
        channel("C1", "dev-alerts", true),
        channel("C2", "alerts", true),
        channel("C3", "alerts-old", false),
        channel("C4", "design", true),
    ];
    let ids =
        |found: Vec<LeftOutChannel>| -> Vec<String> { found.into_iter().map(|c| c.id).collect() };
    assert_eq!(
        ids(left_out_matches(&channels, &[], "#Alert")),
        ["C2", "C1"]
    );
    assert_eq!(
        ids(left_out_matches(&channels, &["C2".into()], "alert")),
        ["C1"]
    );
    assert!(left_out_matches(&channels, &[], " ").is_empty());
    // A word start ranks above a name that holds it mid-word.
    let ops = [
        channel("C5", "devops", true),
        channel("C6", "team-ops", true),
    ];
    assert_eq!(ids(left_out_matches(&ops, &[], "ops")), ["C6", "C5"]);
    let left = left_out_channels(&channels, &["C4".into(), "CGONE".into()]);
    assert_eq!(left[0].label, "#design");
    assert_eq!(left[1].label, "Unknown channel");
}
