//! A group DM with a name of its own.

use crate::realtime_support::*;

fn found(v: &ViewState, query: &str) -> Vec<String> {
    let rows = slack_core::jump_results(query, &v.jump_items(), &[], 10);
    rows.into_iter().map(|r| r.item.id).collect()
}

#[tokio::test(start_paused = true)]
async fn a_named_group_shows_its_name_and_is_found_by_it_and_by_its_people() {
    let (f, gw) = fake();
    f.boot.lock().unwrap().mpims[0].name = "Launch crew".into();
    let r = start(f, gw).await;
    let v = r.open("G1", 0).await;
    assert_eq!(row(&v, "G1").name, "Launch crew");
    assert_eq!(v.header().unwrap().title, "Launch crew");
    // "Peer U2" is in it.
    for query in ["launch", "U2"] {
        assert!(found(&v, query).contains(&"G1".into()), "{query}");
    }

    r.event(Event::ChannelRenamed {
        channel: "G1".into(),
        name: "Ship room".into(),
    });
    let v = r.until(|v| row(v, "G1").name == "Ship room").await;
    assert_eq!(found(&v, "ship"), ["G1"]);

    // The name taken away: Slack's handle again, so the people name it.
    r.event(Event::ChannelRenamed {
        channel: "G1".into(),
        name: "mpdm-u1--u2-1".into(),
    });
    let v = r.until(|v| row(v, "G1").name == "Peer U1, Peer U2").await;
    assert!(found(&v, "U2").contains(&"G1".into()));
    assert!(found(&v, "ship").is_empty());
}
