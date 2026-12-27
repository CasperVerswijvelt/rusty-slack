//! Your own presence: away by hand and the dot, from commands, events and reads.

use crate::realtime_support::*;

/// The dot, and away by hand.
type Own = (Option<Presence>, bool);
const AWAY: Own = (Some(Presence::Away), true);
const ACTIVE: Own = (Some(Presence::Active), false);
const IDLE: Own = (Some(Presence::Away), false);

fn own(v: &ViewState) -> Own {
    (v.self_presence, v.self_away)
}

fn answer(presence: Presence, manual_away: bool) -> Option<OwnPresence> {
    Some(OwnPresence {
        presence,
        manual_away,
    })
}

fn set(r: &Run, away: bool) {
    r.send(Command::Availability(Availability::SetPresence { away }));
}

fn manual(r: &Run, presence: Presence) {
    r.event(Event::ManualPresenceChange { presence });
}

fn reported(r: &Run, presence: Presence) {
    r.event(Event::PresenceChange {
        users: vec![ME.into()],
        presence,
    });
}

fn sent(calls: &Mutex<Vec<String>>) -> Vec<String> {
    let calls = calls.lock().unwrap();
    calls
        .iter()
        .filter(|c| c.starts_with("away "))
        .cloned()
        .collect()
}

#[tokio::test(start_paused = true)]
async fn set_presence_shows_at_once_and_is_undone_on_refusal() {
    let (f, gw) = fake();
    *f.own.lock().unwrap() = answer(Presence::Active, false);
    f.away_fails.store(true, Ordering::SeqCst);
    let gate = f.away_gate.clone();
    hold(&gate);
    let r = start(f, gw).await;
    r.until(|v| own(v) == ACTIVE).await;
    set(&r, true);
    let v = r.until(|v| own(v) == AWAY).await;
    assert!(v.toast.is_none(), "before the answer");
    release(&gate);
    let v = r.until(|v| own(v) == ACTIVE && v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't change your availability. Slack had a problem. Please try again."
    );
}

#[tokio::test(start_paused = true)]
async fn quick_changes_end_on_the_last_one_call_at_a_time() {
    let (f, gw) = fake();
    let (gate, calls) = (f.away_gate.clone(), f.calls.clone());
    hold(&gate);
    let r = start(f, gw).await;
    set(&r, true);
    r.settle().await;
    for away in [false, true, false] {
        set(&r, away);
    }
    r.settle().await;
    assert_eq!(own(&r.core.view()), ACTIVE);
    assert_eq!(sent(&calls), ["away true"], "one in flight");
    release(&gate);
    r.settle().await;
    assert_eq!(sent(&calls), ["away true", "away false"]);
    assert_eq!(own(&r.core.view()), ACTIVE);
}

/// The first of two is taken, the last refused: back to what Slack has, not to the start.
#[tokio::test(start_paused = true)]
async fn refusal_returns_to_the_last_value_slack_took() {
    let (f, gw) = fake();
    *f.own.lock().unwrap() = answer(Presence::Active, false);
    let (gate, fails) = (f.away_gate.clone(), f.away_fails.clone());
    hold(&gate);
    let r = start(f, gw).await;
    set(&r, true);
    r.until(|v| own(v) == AWAY).await;
    r.settle().await;
    set(&r, false);
    r.until(|v| own(v) == ACTIVE).await;
    let held = gate.lock().unwrap().clone().unwrap();
    held.add_permits(1);
    r.settle().await;
    fails.store(true, Ordering::SeqCst);
    release(&gate);
    r.until(|v| own(v) == AWAY && v.toast.is_some()).await;
}

#[tokio::test(start_paused = true)]
async fn reconnect_reads_away_set_elsewhere_and_a_failed_read_keeps_it() {
    let (f, gw) = fake();
    let answers = f.own.clone();
    *answers.lock().unwrap() = answer(Presence::Active, false);
    let r = start(f, gw).await;
    r.until(|v| own(v) == ACTIVE).await;
    *answers.lock().unwrap() = answer(Presence::Away, true);
    reconnect(&r).await;
    r.until(|v| own(v) == AWAY).await;
    *answers.lock().unwrap() = None;
    reconnect(&r).await;
    r.settle().await;
    let v = r.core.view();
    assert_eq!(own(&v), AWAY);
    assert!(v.toast.is_none());
}

/// A read that began before a change of yours, an event, or a newer read is dropped.
#[tokio::test(start_paused = true)]
async fn stale_reads_are_dropped() {
    let changes: [fn(&Run); 2] = [|r| set(r, true), |r| manual(r, Presence::Away)];
    for change in changes {
        let (f, gw) = fake();
        *f.own.lock().unwrap() = answer(Presence::Active, false);
        let gate = f.own_gate.clone();
        hold(&gate);
        let r = start(f, gw).await;
        change(&r);
        r.until(|v| own(v) == AWAY).await;
        r.settle().await;
        release(&gate);
        r.settle().await;
        assert_eq!(own(&r.core.view()), AWAY);
    }
}

/// The answer to `presence_query` comes in during the read: by hand still counts, and the
/// event's dot is the newer one.
#[tokio::test(start_paused = true)]
async fn a_report_during_the_read_keeps_the_read() {
    for (by_hand, want) in [(true, AWAY), (false, IDLE)] {
        let (f, gw) = fake();
        *f.own.lock().unwrap() = answer(Presence::Active, by_hand);
        let gate = f.own_gate.clone();
        hold(&gate);
        let r = start(f, gw).await;
        reported(&r, Presence::Away);
        r.until(|v| own(v) == IDLE).await;
        release(&gate);
        r.settle().await;
        assert_eq!(own(&r.core.view()), want);
    }
}

#[tokio::test(start_paused = true)]
async fn reports_change_the_dot_only_and_never_turn_it_on_while_away_by_hand() {
    let (f, gw) = fake();
    let r = start(f, gw).await;
    assert_eq!(own(&r.core.view()), (None, false));
    reported(&r, Presence::Away);
    r.until(|v| own(v) == IDLE).await;
    manual(&r, Presence::Away);
    r.until(|v| own(v) == AWAY).await;
    reported(&r, Presence::Active);
    r.settle().await;
    assert_eq!(own(&r.core.view()), AWAY);
    manual(&r, Presence::Active);
    r.until(|v| own(v) == ACTIVE).await;
}

/// Another client may have set you active: asked once per report, never two at a time.
#[tokio::test(start_paused = true)]
async fn an_active_report_while_away_by_hand_reads_again() {
    let (f, gw) = fake();
    *f.own.lock().unwrap() = answer(Presence::Away, true);
    let (own_now, gate, calls) = (f.own.clone(), f.own_gate.clone(), f.calls.clone());
    let r = start(f, gw).await;
    r.until(|v| own(v) == AWAY).await;
    let reads = || {
        let calls = calls.lock().unwrap();
        calls.iter().filter(|c| *c == "get presence").count()
    };
    let before = reads();
    // Of someone else, or away: nothing to ask.
    r.event(Event::PresenceChange {
        users: vec!["U1".into()],
        presence: Presence::Active,
    });
    reported(&r, Presence::Away);
    r.settle().await;
    assert_eq!(reads(), before);

    hold(&gate);
    reported(&r, Presence::Active);
    r.settle().await;
    assert_eq!(reads(), before + 1);
    // More reports during the read: one more read once it is done, for the last of them.
    *own_now.lock().unwrap() = answer(Presence::Active, false);
    reported(&r, Presence::Active);
    reported(&r, Presence::Active);
    r.settle().await;
    assert_eq!(reads(), before + 1);
    release(&gate);
    r.until(|v| own(v) == ACTIVE).await;
    r.settle().await;
    assert_eq!(reads(), before + 2);
}

/// Slack still has you away: that settles it.
#[tokio::test(start_paused = true)]
async fn a_read_that_confirms_away_does_not_repeat() {
    let (f, gw) = fake();
    *f.own.lock().unwrap() = answer(Presence::Active, true);
    let (own_now, calls) = (f.own.clone(), f.calls.clone());
    let r = start(f, gw).await;
    r.until(|v| own(v) == AWAY).await;
    let before = calls.lock().unwrap().len();
    reported(&r, Presence::Active);
    r.settle().await;
    // A failed read is not tried again either.
    *own_now.lock().unwrap() = None;
    reported(&r, Presence::Active);
    r.settle().await;
    assert_eq!(calls.lock().unwrap()[before..], ["get presence"; 2]);
    assert_eq!(own(&r.core.view()), AWAY);
}
