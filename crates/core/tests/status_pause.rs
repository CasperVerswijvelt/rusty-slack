//! "Pause notifications" of a status: which pause is the status's own, and what a later save,
//! clear, pause or restart does to it; the recents. The shared fake source, paused tokio time.

mod notify_support;

use notify_support::*;
use slack_api::DndInfo;
use slack_core::*;
use slack_store::Store;

const HOUR: i64 = 3600;

type Step = fn(&Run);

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn save(r: &Run, text: &str, clear: ClearAfter, pause: bool) {
    r.send(Command::Availability(Availability::SetStatus {
        text: text.into(),
        emoji: "bus".into(),
        clear,
        pause,
    }));
}

fn clear(r: &Run) {
    r.send(Command::Availability(Availability::ClearStatus));
}

fn pause(r: &Run, until: i64) {
    r.send(Command::Snooze {
        pause: PauseFor::At(until),
    });
}

fn ours(r: &Run) -> bool {
    r.core.view().status_dialog.paused_by_status
}

/// The snooze and resume calls so far.
fn dnd(r: &Run) -> Vec<String> {
    let mut writes = r.s.writes();
    writes.retain(|w| w.contains("snooze"));
    writes
}

fn snoozed(end: Option<i64>) -> DndInfo {
    DndInfo {
        snooze_enabled: true,
        snooze_end: end,
        ..Default::default()
    }
}

/// Nothing is paused.
fn slack() -> Shared {
    Shared {
        dnd: Some(DndInfo::default()).into(),
        ..Default::default()
    }
}

/// Someone pauses for `hours` on another device.
fn pause_elsewhere(r: &Run, hours: i64) {
    *r.s.dnd.lock().unwrap() = Some(snoozed(Some(now() + hours * HOUR)));
}

fn toast(r: &Run) -> Option<String> {
    r.core.view().toast.as_ref().map(|t| t.text.clone())
}

fn hold(r: &Run, on: bool) {
    r.s.hold.store(on, std::sync::atomic::Ordering::SeqCst);
}

async fn release(r: &Run) {
    r.s.release.notify_one();
    r.settle().await;
}

fn slash(r: &Run, text: &str) {
    r.send(Command::RunSlash {
        conversation: "C1".into(),
        thread: None,
        doc: Doc::from_mrkdwn(text),
    });
}

#[tokio::test(start_paused = true)]
async fn the_pause_follows_the_accepted_status() {
    let r = start(slack()).await;
    save(&r, "Out", ClearAfter::Minutes30, true);
    r.settle().await;
    assert_eq!(r.s.writes(), ["status :bus: Out", "snooze 30"]);
    assert!(ours(&r));
    // No end: nothing to pause until.
    let r = start(slack()).await;
    save(&r, "Out", ClearAfter::Never, true);
    r.settle().await;
    assert_eq!(r.s.writes(), ["status :bus: Out"]);
}

#[tokio::test(start_paused = true)]
async fn a_refused_status_pauses_nothing_and_a_refused_pause_keeps_the_status() {
    let r = start(slack()).await;
    *r.s.refuse.lock().unwrap() = Some("status");
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    let v = r.core.view();
    assert!(dnd(&r).is_empty() && v.self_status.is_none());
    assert!(v.status_dialog.recents.is_empty());

    *r.s.refuse.lock().unwrap() = Some("snooze");
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.self_status.as_ref().unwrap().text, "Out");
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Couldn't pause notifications. Try again."
    );
    assert!(!v.dnd_badge && !v.status_dialog.paused_by_status);
}

#[tokio::test(start_paused = true)]
async fn clearing_ends_our_pause_after_a_restart() {
    let path =
        std::env::temp_dir().join(format!("slack-core-status-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let r = start_with(slack(), Store::open(&path).unwrap()).await;
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    drop(r);
    let s = slack();
    *s.dnd.lock().unwrap() = Some(snoozed(Some(now() + HOUR)));
    let r = start_with(s, Store::open(&path).unwrap()).await;
    assert_eq!(r.core.view().status_dialog.recents[0].text, "Out");
    clear(&r);
    r.settle().await;
    assert_eq!(r.s.writes(), ["status", "end snooze"]);
    drop(r);
    assert_eq!(Store::open(&path).unwrap().status_pause().unwrap(), None);
    let _ = std::fs::remove_file(&path);
}

/// The record against what `dnd.info` said (`None`: it failed).
#[tokio::test(start_paused = true)]
async fn the_record_counts_only_while_it_matches_the_pause() {
    let end = now() + HOUR;
    for (record, info, own) in [
        (end, Some(snoozed(Some(end + 3))), true),
        (end, Some(snoozed(Some(end + 60))), false),
        (end, Some(snoozed(None)), false),
        (end, Some(DndInfo::default()), false),
        (now() - 60, Some(snoozed(Some(now() - 60))), false),
        // Unknown: left alone.
        (end, None, false),
    ] {
        let s = slack();
        *s.dnd.lock().unwrap() = info.clone();
        let store = Store::open_in_memory().unwrap();
        store.put_status_pause(Some(record)).unwrap();
        let r = start_with(s, store).await;
        clear(&r);
        r.settle().await;
        assert_eq!(!dnd(&r).is_empty(), own, "{record} {info:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_manual_pause_or_resume_takes_the_pause_over() {
    let r = start(slack()).await;
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    // The same end, but chosen by hand.
    pause(&r, now() + HOUR);
    r.settle().await;
    assert!(!ours(&r));
    clear(&r);
    r.settle().await;
    assert_eq!(dnd(&r), ["snooze 60", "snooze 60"]);

    save(&r, "Out", ClearAfter::Hours4, true);
    r.settle().await;
    slash(&r, "/dnd off");
    r.settle().await;
    clear(&r);
    r.settle().await;
    assert_eq!(dnd(&r)[2..], ["snooze 240", "end snooze"]);
}

#[tokio::test(start_paused = true)]
async fn a_refused_manual_change_leaves_the_pause_ours() {
    let r = start(slack()).await;
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    *r.s.refuse.lock().unwrap() = Some("snooze 120");
    pause(&r, now() + 2 * HOUR);
    r.settle().await;
    assert!(ours(&r));
    // Nor does a refused resume by the status forget it.
    *r.s.refuse.lock().unwrap() = Some("end");
    clear(&r);
    r.settle().await;
    let text = r.core.view().toast.as_ref().unwrap().text.clone();
    assert_eq!(text, "Couldn't resume notifications. Try again.");
    *r.s.refuse.lock().unwrap() = None;
    clear(&r);
    r.settle().await;
    assert_eq!(dnd(&r)[2..], ["end snooze", "end snooze"]);
    assert!(!r.core.view().dnd_badge);
}

#[tokio::test(start_paused = true)]
async fn a_pause_that_lasts_as_long_is_left_alone() {
    let end = now() + 4 * HOUR;
    for (other, clear_after, sent) in [
        (Some(end), ClearAfter::Hour1, vec![]),
        (None, ClearAfter::Hour1, vec![]),
        (
            Some(now() + HOUR),
            ClearAfter::Hours4,
            vec!["snooze 240", "end snooze"],
        ),
    ] {
        let s = slack();
        *s.dnd.lock().unwrap() = Some(snoozed(other));
        let r = start(s).await;
        save(&r, "Out", clear_after, true);
        r.settle().await;
        assert_eq!(ours(&r), !sent.is_empty());
        clear(&r);
        r.settle().await;
        assert_eq!(dnd(&r), sent, "{other:?}");
    }
}

/// `dnd.info` failed at the sync: it is asked again before a pause could cut a longer one short.
#[tokio::test(start_paused = true)]
async fn an_unknown_pause_is_read_before_pausing() {
    let r = start(Shared::default()).await;
    *r.s.dnd.lock().unwrap() = Some(snoozed(Some(now() + 4 * HOUR)));
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    assert!(dnd(&r).is_empty() && !ours(&r));
}

#[tokio::test(start_paused = true)]
async fn saving_again_moves_or_ends_our_pause() {
    let r = start(slack()).await;
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    let end = r.core.view().self_status.clone().unwrap().expires_at;
    // The same end: nothing to send.
    save(&r, "Still out", ClearAfter::At(end.unwrap()), true);
    r.settle().await;
    assert_eq!(dnd(&r), ["snooze 60"]);
    // Shorter.
    save(&r, "Out", ClearAfter::Minutes30, true);
    r.settle().await;
    assert_eq!(dnd(&r)[1..], ["snooze 30"]);
    assert!(ours(&r));
    save(&r, "Out", ClearAfter::Hour1, false);
    r.settle().await;
    assert_eq!(dnd(&r)[2..], ["end snooze"]);
    assert!(!ours(&r));
}

#[tokio::test(start_paused = true)]
async fn a_clear_during_the_pause_call_ends_it_afterwards() {
    let r = start(slack()).await;
    r.s.hold.store(true, std::sync::atomic::Ordering::SeqCst);
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    r.s.release.notify_one();
    r.settle().await;
    r.s.hold.store(false, std::sync::atomic::Ordering::SeqCst);
    clear(&r);
    r.settle().await;
    assert_eq!(r.s.writes(), ["status :bus: Out", "snooze 60", "status"]);
    r.s.release.notify_one();
    r.settle().await;
    assert_eq!(dnd(&r), ["snooze 60", "end snooze"]);
    assert!(!r.core.view().dnd_badge);
}

/// Only the latest save runs its pause step.
#[tokio::test(start_paused = true)]
async fn an_overtaken_save_pauses_nothing() {
    let r = start(slack()).await;
    r.s.hold.store(true, std::sync::atomic::Ordering::SeqCst);
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    r.s.hold.store(false, std::sync::atomic::Ordering::SeqCst);
    save(&r, "Back soon", ClearAfter::Hour1, false);
    r.settle().await;
    r.s.release.notify_one();
    r.settle().await;
    assert!(dnd(&r).is_empty());
}

/// A refused request changes nothing, so the pause is what the newest accepted one asked for:
/// (the save or clear before, the refused one after, the calls about the pause).
#[tokio::test(start_paused = true)]
async fn a_refused_request_leaves_the_pause_to_the_accepted_one() {
    let first: [(Step, &[&str]); 2] = [
        (
            |r| save(r, "Out", ClearAfter::Hours4, true),
            &["snooze 240"],
        ),
        (clear, &["end snooze"]),
    ];
    for (accepted, sent) in first {
        for refused_first in [false, true] {
            let r = start(slack()).await;
            save(&r, "Before", ClearAfter::Hour1, true);
            r.settle().await;
            hold(&r, true);
            accepted(&r);
            r.settle().await;
            *r.s.refuse.lock().unwrap() = Some("status :bus: Refused");
            hold(&r, !refused_first);
            save(&r, "Refused", ClearAfter::Minutes30, false);
            r.settle().await;
            assert_eq!(dnd(&r), ["snooze 60"], "one is still on its way");
            hold(&r, false);
            release(&r).await;
            release(&r).await;
            assert_eq!(dnd(&r)[1..], *sent, "refused first: {refused_first}");
        }
    }
}

/// A resume by hand while the newer save is on its way is newer than the accepted one.
#[tokio::test(start_paused = true)]
async fn a_waiting_pause_gives_way_to_a_manual_resume() {
    let r = start(slack()).await;
    hold(&r, true);
    save(&r, "Out", ClearAfter::Hour1, true);
    save(&r, "Refused", ClearAfter::Hour1, true);
    r.settle().await;
    *r.s.refuse.lock().unwrap() = Some("status :bus: Refused");
    hold(&r, false);
    release(&r).await;
    r.send(Command::EndSnooze);
    r.settle().await;
    release(&r).await;
    assert_eq!(dnd(&r), ["end snooze"]);
}

/// A longer pause set on the phone while this computer slept: `dnd_updated` was missed.
#[tokio::test(start_paused = true)]
async fn a_pause_set_elsewhere_while_offline_is_left_alone() {
    let steps: [Step; 2] = [clear, |r| save(r, "Out", ClearAfter::Hours4, true)];
    for step in steps {
        let r = start(slack()).await;
        save(&r, "Out", ClearAfter::Hour1, true);
        r.settle().await;
        pause_elsewhere(&r, 8);
        r.s.hold_dnd
            .store(true, std::sync::atomic::Ordering::SeqCst);
        r.reconnect();
        r.settle().await;
        // Slack takes it before the answer to `dnd.info` is there.
        step(&r);
        r.settle().await;
        assert_eq!(dnd(&r), ["snooze 60"]);
        r.s.hold_dnd
            .store(false, std::sync::atomic::Ordering::SeqCst);
        r.s.release_dnd.notify_waiters();
        r.settle().await;
        assert_eq!(dnd(&r), ["snooze 60"]);
        assert!(!ours(&r) && toast(&r).is_none());
    }
}

#[tokio::test(start_paused = true)]
async fn a_pause_that_cannot_be_read_is_not_ended_or_moved() {
    let r = start(slack()).await;
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    *r.s.dnd.lock().unwrap() = None;
    r.reconnect();
    r.settle().await;
    save(&r, "Out", ClearAfter::Minutes30, true);
    r.settle().await;
    let text = "Couldn't pause notifications. Try again.";
    assert_eq!(toast(&r).as_deref(), Some(text));
    clear(&r);
    r.settle().await;
    let text = "Couldn't resume notifications. Try again.";
    assert_eq!(toast(&r).as_deref(), Some(text));
    assert_eq!(dnd(&r), ["snooze 60"]);
    // Still known as ours: once it can be read, a clear ends it.
    *r.s.dnd.lock().unwrap() = Some(snoozed(Some(now() + HOUR)));
    clear(&r);
    r.settle().await;
    assert_eq!(dnd(&r), ["snooze 60", "end snooze"]);
}

#[tokio::test(start_paused = true)]
async fn slash_status_ends_our_pause_and_is_a_recent() {
    let r = start(slack()).await;
    r.open("C1").await;
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    slash(&r, "/status :pizza: Lunch");
    r.settle().await;
    assert_eq!(dnd(&r), ["snooze 60", "end snooze"]);
    let recents = &r.core.view().status_dialog.recents;
    let got: Vec<_> = recents
        .iter()
        .map(|s| (s.emoji.name.as_str(), s.text.as_str(), s.clear))
        .collect();
    assert_eq!(
        got,
        [
            ("pizza", "Lunch", ClearAfter::Never),
            ("bus", "Out", ClearAfter::Hour1)
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn an_end_that_passed_or_is_too_far_is_refused() {
    for end in [now() - 1, now() + 366 * 24 * HOUR] {
        let r = start(slack()).await;
        save(&r, "Out", ClearAfter::At(end), true);
        r.settle().await;
        let v = r.core.view();
        assert!(v.self_status.is_none() && v.toast.is_some());
        assert!(r.s.writes().is_empty());
    }
}

/// Slack takes the status only after the resume, which is the newer wish. A save sent after
/// the resume pauses again, whichever Slack answers first.
#[tokio::test(start_paused = true)]
async fn a_manual_resume_overrules_a_save_still_on_its_way() {
    for save_again in [false, true] {
        let r = start(slack()).await;
        r.send(Command::Snooze {
            pause: PauseFor::Minutes(30),
        });
        r.settle().await;
        hold(&r, true);
        save(&r, "Out", ClearAfter::Hour1, true);
        r.settle().await;
        hold(&r, false);
        r.send(Command::EndSnooze);
        r.settle().await;
        let mut sent = vec!["snooze 30", "end snooze"];
        if save_again {
            save(&r, "Away", ClearAfter::Hours4, true);
            r.settle().await;
            sent.push("snooze 240");
        }
        release(&r).await;
        assert_eq!(dnd(&r), sent);
    }
}

/// The answer to `dnd.info` is from before a pause set on the phone, whose event came first.
#[tokio::test(start_paused = true)]
async fn an_event_during_the_read_is_newer_than_its_answer() {
    let r = start(slack()).await;
    save(&r, "Out", ClearAfter::Hour1, true);
    r.settle().await;
    r.s.hold_dnd
        .store(true, std::sync::atomic::Ordering::SeqCst);
    r.reconnect();
    r.settle().await;
    r.event(slack_api::Event::DndUpdated(snoozed(Some(
        now() + 8 * HOUR,
    ))));
    r.settle().await;
    r.s.hold_dnd
        .store(false, std::sync::atomic::Ordering::SeqCst);
    r.s.release_dnd.notify_waiters();
    r.settle().await;
    assert!(r.core.view().dnd_badge && !ours(&r));
    // The state is known: a clear leaves that pause alone, without a word.
    clear(&r);
    r.settle().await;
    assert_eq!(dnd(&r), ["snooze 60"]);
    assert_eq!(toast(&r), None);
}

#[tokio::test(start_paused = true)]
async fn two_refused_saves_go_back_to_the_status_slack_has() {
    let r = start(slack()).await;
    save(&r, "Before", ClearAfter::Hour1, false);
    r.settle().await;
    hold(&r, true);
    save(&r, "One", ClearAfter::Hour1, false);
    r.settle().await;
    save(&r, "Two", ClearAfter::Hour1, false);
    r.settle().await;
    *r.s.refuse.lock().unwrap() = Some("status");
    let shown = |r: &Run| r.core.view().self_status.as_ref().unwrap().text.clone();
    release(&r).await;
    assert_eq!(shown(&r), "Two");
    release(&r).await;
    assert_eq!(shown(&r), "Before");
}
