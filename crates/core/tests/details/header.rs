//! The header's people and what its loads count as pending.

use super::details_support::*;
use slack_core::*;
use std::sync::atomic::Ordering;

#[tokio::test(start_paused = true)]
async fn header_people_count_then_first_faces() {
    let s = Shared::plain();
    *s.member_pages.lock().unwrap() = vec![vec![
        "U0".into(),
        "U1".into(),
        "U2".into(),
        "U3".into(),
        "U4".into(),
    ]];
    let r = start(s).await;
    // The count comes with the facts read on open; no faces until the members load.
    let v = r.open("C2", DetailsTab::About).await;
    assert_eq!(v.header_people.count, 5);
    assert!(v.header_people.faces.is_empty());
    let v = r.members("C2").await;
    assert_eq!(v.header_people.count, 5);
    let ids: Vec<_> = v
        .header_people
        .faces
        .iter()
        .map(|f| f.user.as_str())
        .collect();
    assert_eq!(ids, ["U0", "U1", "U2"]);
}

/// What the open channel's header waits on is counted: a `--snap --settle` capture waits for it.
#[tokio::test(start_paused = true)]
async fn pending_loads_cover_the_facts_of_the_open_channel() {
    let s = Shared::plain();
    s.hold_info.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.send(Command::OpenChannel("C2".into()));
    let v = r
        .until(|v| v.selected.as_deref() == Some("C2") && r.core.pending_loads() > 0)
        .await;
    assert_eq!(v.header_people.count, 0);
    r.s.release_info.notify_one();
    r.idle().await;
    let v = r.core.view();
    assert_eq!(v.header_people.count, 5);
    assert_eq!(v.channel_topic, "Ship it");
}

/// A facts load that fails ends the wait too: the capture shows the header without them.
#[tokio::test(start_paused = true)]
async fn failed_facts_load_stops_counting_as_pending() {
    let s = Shared::plain();
    s.infos.lock().unwrap().remove("C2");
    let r = start(s).await;
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.idle().await;
    assert_eq!(r.core.view().header_people.count, 0);
    assert!(r.s.info_calls.load(Ordering::SeqCst) >= 1);
}

/// Counting a load costs no publish: one open is as many view changes as its loads make.
#[tokio::test(start_paused = true)]
async fn counting_loads_adds_no_publish() {
    let r = start(Shared::plain()).await;
    let before = r.changes.load(Ordering::SeqCst);
    r.send(Command::OpenChannel("C2".into()));
    r.until(|v| v.selected.as_deref() == Some("C2")).await;
    r.idle().await;
    r.settle().await;
    let opened = r.changes.load(Ordering::SeqCst) - before;
    assert!(opened <= LIMIT, "one open published {opened} times");
}

/// Publishes one open makes: 6 with the counter silent, 10 when each load's end published.
const LIMIT: usize = 6;

/// Two topics in a row, both refused: Slack still has the first one, and the form keeps the last.
#[tokio::test(start_paused = true)]
async fn two_refused_topics_end_on_the_first() {
    let r = start(Shared::plain()).await;
    r.open("C2", DetailsTab::About).await;
    r.s.hold.store(true, Ordering::SeqCst);
    *r.s.write_error.lock().unwrap() = Some("restricted_action");
    for topic in ["A", "B"] {
        r.send(Command::SetTopic {
            conversation: "C2".into(),
            topic: topic.into(),
        });
        r.settle().await;
        assert_eq!(r.core.view().channel_topic, topic);
    }
    assert_eq!(r.s.writes(), ["topic C2 A"], "one call at a time");
    r.s.release.notify_one();
    r.settle().await;
    assert_eq!(r.s.writes(), ["topic C2 A", "topic C2 B"]);
    let v = r.core.view();
    assert_eq!(v.channel_topic, "B");
    assert!(v.toast.is_none(), "A was replaced by you");
    r.s.release.notify_one();
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(v.channel_topic, "Ship it");
    assert_eq!(
        v.refused_form(&FormKey::Topic("C2".into())),
        Some(&FormText::Text("B".into()))
    );
}

fn set_topic(r: &Run, topic: &str) {
    r.send(Command::SetTopic {
        conversation: "C2".into(),
        topic: topic.into(),
    });
}

/// No answer and no read after it: the toast says so, and the form keeps what was typed.
#[tokio::test(start_paused = true)]
async fn a_topic_slack_may_not_have_stays_in_the_form() {
    let r = start(Shared::plain()).await;
    r.open("C2", DetailsTab::About).await;
    *r.s.write_error.lock().unwrap() = Some("503");
    r.s.infos.lock().unwrap().clear();
    set_topic(&r, "A");
    let v = r.until(|v| v.toast.is_some()).await;
    let toast = &v.toast.as_ref().unwrap().text;
    assert!(toast.starts_with("Slack didn't answer."), "{toast}");
    assert_eq!(v.channel_topic, "A");
    assert_eq!(
        v.refused_form(&FormKey::Topic("C2".into())),
        Some(&FormText::Text("A".into()))
    );
}

/// After a lost answer only the sent text, as Slack writes it, says the topic was taken.
#[tokio::test(start_paused = true)]
async fn a_lost_topic_ends_on_what_slack_has() {
    for (slack, taken) in [("A &amp; B", true), ("Ann's", false)] {
        let r = start(Shared::plain()).await;
        r.open("C2", DetailsTab::About).await;
        *r.s.write_error.lock().unwrap() = Some("503");
        r.s.info_mut("C2", |i| i.topic.value = slack.into());
        set_topic(&r, "A & B ");
        r.settle().await;
        let v = r.core.view();
        let kept = v.refused_form(&FormKey::Topic("C2".into()));
        if taken {
            assert!(v.toast.is_none() && kept.is_none());
        } else {
            assert_eq!(v.channel_topic, slack);
            assert_eq!(kept, Some(&FormText::Text("A & B ".into())));
            let toast = &v.toast.as_ref().unwrap().text;
            assert!(toast.starts_with("Couldn't save the topic"), "{toast}");
        }
    }
}
