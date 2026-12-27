//! The gateway against our own create and delete on their way: a section shows once, and one
//! deleted elsewhere stays gone.

use super::*;

const REFUSAL: &str = "Couldn't delete the section. Slack had a problem. Please try again.";

fn created(id: &str) -> Event {
    Event::SectionUpserted {
        id: id.into(),
        name: Some("Ops".into()),
        emoji: Some(String::new()),
        kind: Some(ApiSectionKind::Standard),
        next_id: Some("LCH".into()),
        last_update: None,
    }
}

fn create(channels: &[&str]) -> Command {
    Command::CreateSection {
        name: "Ops".into(),
        emoji: String::new(),
        channels: channels.iter().map(|c| c.to_string()).collect(),
    }
}

/// The ids of the sections named Ops.
fn ops(v: &ViewState) -> Vec<String> {
    let named = v.sections.iter().filter(|s| s.title == "Ops");
    named.map(|s| s.id.clone()).collect()
}

fn gated() -> (Fake, UnboundedSender<GatewayEvent>, Arc<Semaphore>) {
    let (mut f, gw) = fake();
    let gate = Arc::new(Semaphore::new(0));
    f.gate = Some(gate.clone());
    (f, gw, gate)
}

#[tokio::test(start_paused = true)]
async fn an_event_before_the_create_reply_settles_the_pending_section() {
    let (f, gw, gate) = gated();
    let r = start(f, gw).await;
    r.send(create(&["C3"]));
    r.settle().await;
    r.event(created("LNEW"));
    let v = r.until(|v| ops(v) == ["LNEW"]).await;
    assert_eq!(section_of(&v, "C3").as_deref(), Some("LNEW"));
    // Takes moves at once; they wait their turn.
    r.send(Command::MoveToSection {
        channels: vec!["C2".into()],
        section: "LNEW".into(),
    });
    r.settle().await;
    gate.add_permits(10);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(ops(&v), ["LNEW"]);
    for c in ["C2", "C3"] {
        assert_eq!(section_of(&v, c).as_deref(), Some("LNEW"), "{c}");
    }
    let moves: Vec<Call> = r.calls().into_iter().skip(1).collect();
    assert_eq!(
        moves,
        [
            Call::Move {
                insert: pairs(&[("LNEW", &["C3"])]),
                remove: pairs(&[("LCH", &["C3"])]),
            },
            Call::Move {
                insert: pairs(&[("LNEW", &["C2"])]),
                remove: pairs(&[("LPR", &["C2"])]),
            },
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn an_event_after_the_create_reply_adds_nothing() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    r.send(create(&["C3"]));
    r.until(|v| ops(v) == ["LNEW"]).await;
    r.event(created("LNEW"));
    r.settle().await;
    assert_eq!(ops(&r.core.view()), ["LNEW"]);
}

/// Another client makes a section of the same name while ours is being made.
#[tokio::test(start_paused = true)]
async fn another_section_of_the_same_name_stays_its_own() {
    for ours_heard in [false, true] {
        let (f, gw, gate) = gated();
        let r = start(f, gw).await;
        r.send(create(&["C3"]));
        r.settle().await;
        r.event(created("LOTH"));
        r.until(|v| ops(v) == ["LOTH"]).await;
        if ours_heard {
            r.event(created("LNEW"));
            r.until(|v| ops(v).len() == 2).await;
        }
        gate.add_permits(10);
        r.settle().await;
        let v = r.core.view();
        let mut ids = ops(&v);
        ids.sort();
        assert_eq!(ids, ["LNEW", "LOTH"], "{ours_heard}");
        assert_eq!(
            section_of(&v, "C3").as_deref(),
            Some("LNEW"),
            "{ours_heard}"
        );
        r.event(created("LNEW"));
        r.settle().await;
        assert_eq!(ops(&r.core.view()).len(), 2);
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_create_leaves_a_section_of_the_same_name() {
    let (f, gw, gate) = gated();
    let fail = f.fail.clone();
    let r = start(f, gw).await;
    r.send(create(&["C3"]));
    r.settle().await;
    r.event(created("LOTH"));
    r.until(|v| ops(v) == ["LOTH"]).await;
    fail.store(true, Ordering::SeqCst);
    gate.add_permits(1);
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(ops(&v), ["LOTH"]);
    assert_eq!(section_of(&v, "C3").as_deref(), Some("LCH"));
}

#[tokio::test(start_paused = true)]
async fn a_refused_delete_keeps_a_section_deleted_elsewhere_gone() {
    for event_first in [true, false] {
        let (f, gw, gate) = gated();
        let fail = f.fail.clone();
        fail.store(true, Ordering::SeqCst);
        let r = start(f, gw).await;
        let has = |v: &ViewState| v.sections.iter().any(|s| s.id == "LPR");
        r.send(Command::DeleteSection { id: "LPR".into() });
        r.until(|v| !has(v)).await;
        let gone = Event::SectionDeleted { id: "LPR".into() };
        if event_first {
            r.event(gone);
            r.settle().await;
            gate.add_permits(1);
        } else {
            gate.add_permits(1);
            r.until(has).await;
            r.event(gone);
        }
        r.settle().await;
        let v = r.core.view();
        assert!(!has(&v), "event first: {event_first}");
        assert_eq!(section_of(&v, "C2").as_deref(), Some("LCH"));
    }
}

/// The memory of a delete elsewhere ends with our own call.
#[tokio::test(start_paused = true)]
async fn a_refused_delete_restores_a_section_that_still_exists() {
    let (f, gw) = fake();
    f.fail.store(true, Ordering::SeqCst);
    let r = start(f, gw).await;
    r.send(Command::DeleteSection { id: "LPR".into() });
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(v.toast.as_ref().unwrap().text, REFUSAL);
    assert_eq!(section_of(&v, "C2").as_deref(), Some("LPR"));
}
