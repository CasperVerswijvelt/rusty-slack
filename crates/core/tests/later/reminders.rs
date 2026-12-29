//! A due reminder: one notification, and the badge. The wall clock is the test clock; the timers
//! run on paused tokio time.

use super::rereads::MINUTE;
use super::*;
use slack_core::status::advance_test_clock;

/// Lets `secs` pass on both clocks, and what was started then end.
async fn pass(secs: i64) {
    advance_test_clock(secs);
    tokio::time::sleep(Duration::from_secs(secs as u64) + MINUTE).await;
}

async fn moment() {
    tokio::time::sleep(Duration::from_secs(9)).await;
}

fn due(ts: &str, secs: i64) -> Api {
    saved(ts, 10, Some(now() + secs), None)
}

impl Run {
    fn told(&self) -> Vec<Notification> {
        self.core.take_notifications()
    }

    fn edit(&self, f: impl FnOnce(&mut Vec<Api>)) {
        f(&mut self.s.saved.lock().unwrap());
    }

    fn set_due(&self, ts: &str, due: Option<i64>) {
        self.send(Command::SetDue {
            channel: "C1".into(),
            ts: ts.into(),
            due,
        });
    }
}

#[tokio::test(start_paused = true)]
async fn a_due_reminder_tells_once() {
    let r = start(vec![due(T1, 600), due(T2, 7200), due(T3, -600)]).await;
    assert_eq!(r.core.view().later_due, 1, "the overdue one");
    pass(60).await;
    assert!(r.told().is_empty(), "nothing due before the first run");
    pass(600).await;
    let told = r.told();
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].title, "Reminder");
    assert_eq!(told[0].body, "u1 in #general: first");
    assert_eq!(
        told[0].target(),
        NoticeTarget::Message {
            channel: "C1".into(),
            ts: T1.into(),
            thread_ts: None
        }
    );
    assert_eq!(r.core.view().later_due, 2);
    // Slack's own event about it, and the reread that follows.
    r.event(Event::SavedChanged);
    pass(60).await;
    assert!(r.told().is_empty());
    assert!(r.core.take_withdrawn().is_empty());
}

#[tokio::test(start_paused = true)]
async fn slacks_event_first_tells_once_too() {
    let r = start(vec![due(T1, 600)]).await;
    advance_test_clock(601);
    r.event(Event::SavedChanged);
    moment().await;
    assert_eq!(r.told().len(), 1);
    pass(60).await;
    assert!(r.told().is_empty());
}

#[tokio::test(start_paused = true)]
async fn several_in_one_minute_are_one_each() {
    let r = start(vec![due(T1, 600), due(T2, 600), due(R1, 610)]).await;
    pass(620).await;
    let told = r.told();
    let bodies: Vec<&str> = told.iter().map(|n| &*n.body).collect();
    assert_eq!(
        bodies,
        [
            "u1 in #general: first",
            "You in #general: second",
            "u2 in #general: older one"
        ]
    );
    assert_eq!(r.core.view().later_due, 3);
}

#[tokio::test(start_paused = true)]
async fn a_change_elsewhere_just_before_is_seen() {
    let r = start(vec![due(T1, 600), due(T2, 600), due(T3, 600)]).await;
    // Nothing says so on the gateway.
    r.edit(|l| {
        l[0].date_completed = Some(now());
        l[1].date_due = Some(now() + 7200);
        l.remove(2);
    });
    pass(610).await;
    assert!(r.told().is_empty());
    assert_eq!(r.core.view().later_due, 0);
    pass(7200).await;
    assert_eq!(r.told().len(), 1, "at its new time");
}

#[tokio::test(start_paused = true)]
async fn snoozed_it_comes_again_and_the_first_one_goes() {
    let r = start(vec![due(T1, 600)]).await;
    pass(610).await;
    let first = r.told().remove(0).id();
    r.set_due(T1, Some(now() + 610 + 60 + 1200));
    moment().await;
    assert_eq!(r.core.take_withdrawn(), std::slice::from_ref(&first));
    assert_eq!(r.core.view().later_due, 0);
    pass(1300).await;
    let second = r.told().remove(0).id();
    assert_ne!(first, second);
    r.send(Command::CompleteSaved {
        channel: "C1".into(),
        ts: T1.into(),
    });
    moment().await;
    assert_eq!(r.core.take_withdrawn(), [second]);
    assert_eq!(r.core.view().later_due, 0);
    // Undone: due again, told already.
    r.send(Command::UncompleteSaved {
        channel: "C1".into(),
        ts: T1.into(),
    });
    moment().await;
    assert!(r.told().is_empty());
    assert_eq!(r.core.view().later_due, 1);
}

#[tokio::test(start_paused = true)]
async fn paused_is_silent_for_good_and_still_counts() {
    let r = start(vec![due(T1, 600), due(T2, 7200)]).await;
    r.event(Event::DndUpdated(slack_api::DndInfo {
        snooze_enabled: true,
        snooze_end: Some(now() + 3600),
        ..Default::default()
    }));
    pass(610).await;
    assert_eq!(r.core.view().later_due, 1);
    pass(3600).await;
    assert!(r.told().is_empty(), "no burst after the pause");
    pass(3600).await;
    assert_eq!(r.told().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_message_that_is_gone_opens_later() {
    let r = start(vec![due("1600000000.000000", 600)]).await;
    pass(610).await;
    let told = r.told();
    assert_eq!(told[0].body, "A message in #general");
    assert_eq!(told[0].target(), NoticeTarget::Later);
}

#[tokio::test(start_paused = true)]
async fn hidden_text_stays_hidden() {
    let r = start(vec![due(T1, 600), due(T2, 600)]).await;
    r.send(Command::SetChoices(Choices {
        notifications: NotifyChoices {
            show_text: false,
            ..Default::default()
        },
        ..Default::default()
    }));
    pass(610).await;
    let told = r.told();
    assert_eq!(told[0].body, "A message from u1 in #general");
    assert_eq!(told[1].body, "Your message in #general");
}

#[tokio::test(start_paused = true)]
async fn a_me_message_is_told_and_listed_as_a_sentence() {
    let r = start(vec![due(M1, 600)]).await;
    pass(610).await;
    assert_eq!(r.told()[0].body, "In #general: u1 waves");
    let v = r.later(1).await;
    let item = &later(&v).unwrap()[0];
    assert_eq!(item.preview, "u1 waves");
    // The line names them, so no name stands above it.
    assert_eq!(item.author(), "");
}

/// Slack's own direct message about the same reminder.
fn slackbot(ts: &str, about: &str) -> Event {
    let link = about.replace('.', "");
    let text = format!("Reminder: <https://acme.slack.com/archives/C1/p{link}|a message>");
    Event::Message {
        channel: "D9".into(),
        message: msg(ts, "USLACKBOT", &text),
    }
}

#[tokio::test(start_paused = true)]
async fn slacks_own_message_about_it_makes_one_notification() {
    let r = start(vec![due(T1, 600), due(T2, 1200)]).await;
    pass(600).await;
    r.event(slackbot("1700001000.000000", T1));
    moment().await;
    assert_eq!(r.told().len(), 1, "ours was first");
    advance_test_clock(595);
    r.event(slackbot("1700002000.000000", T2));
    moment().await;
    pass(60).await;
    let told = r.told();
    assert_eq!(told.len(), 1, "Slack's was first");
    assert_eq!(told[0].reminder, None);
}

#[tokio::test(start_paused = true)]
async fn slacks_message_in_a_muted_conversation_leaves_ours() {
    let r = start(vec![due(T1, 600), due(T2, 1200)]).await;
    // The conversation is new, so each message also starts a sync, whose prefs have no mute.
    let mute = || {
        r.event(Event::PrefChange {
            name: "muted_channels".into(),
            value: "D9".into(),
        });
    };
    pass(600).await;
    mute();
    r.event(slackbot("1700001000.000000", T1));
    moment().await;
    assert_eq!(r.told().len(), 1, "ours was first");
    advance_test_clock(595);
    mute();
    r.event(slackbot("1700002000.000000", T2));
    moment().await;
    assert_eq!(r.told(), [], "Slack's is muted");
    pass(60).await;
    let told = r.told();
    assert_eq!(told.len(), 1, "Slack's was first");
    assert!(told[0].reminder.is_some());
}

#[tokio::test(start_paused = true)]
async fn a_restart_does_not_tell_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite");
    let run = async |items: Vec<Api>| {
        let s = Shared::default();
        *s.saved.lock().unwrap() = items;
        start_in(s, MediaOptions::default(), Store::open(&path).unwrap()).await
    };
    let items = vec![due(T1, 600), due(T2, 7200), due(T3, -60)];
    let r = run(items.clone()).await;
    pass(610).await;
    assert_eq!(r.told().len(), 1);
    drop(r);
    // Closed until T2 is overdue as well.
    advance_test_clock(10_000);
    let r = run(items.clone()).await;
    moment().await;
    let told: Vec<String> = r.told().into_iter().map(|n| n.ts).collect();
    assert_eq!(told, [T2]);
    drop(r);
    let r = run(items).await;
    moment().await;
    assert!(r.told().is_empty());
}
