//! Notifications: drained on a wake, clicks open the conversation. A recording notifier only:
//! nothing here can reach the system.

use crate::support;

use rune::{Key, Mods, Runtime};
use rusty_slack::badge::RecordingBadge;
use rusty_slack::notify::RecordingNotifier;
use rusty_slack::sound::RecordingPlayer;
use rusty_slack::ui::State;
use slack_core::{
    Command, DemoWorkspace, LaterTab, NoticeCommand, NoticeTarget, Notification, NotifyKind, Sound,
    Source, ViewKind,
};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{
    click, demo_runtime_keys, hover, info, press, settle, wait, wait_state, wait_synced,
};

fn state(notes: &RecordingNotifier) -> State {
    let mut s = State::new(
        None,
        Some(Source::Demo {
            live: false,
            workspace: DemoWorkspace::Main,
        }),
        chrono_tz::Tz::UTC,
    );
    s.set_notifier(Arc::new(notes.clone()));
    s.record_commands();
    s
}

#[test]
fn notifications_drained_on_wake() {
    let notes = RecordingNotifier::default();
    let mut s = state(&notes);
    // Every fifth demo step is a message elsewhere; the third of those mentions you.
    for _ in 0..15 {
        s.demo_tick();
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while notes.posted().is_empty() {
        assert!(Instant::now() < deadline, "no notification posted");
        std::thread::sleep(Duration::from_millis(10));
        s.refresh();
    }
    let seen = notes.posted().len();
    // A wake with nothing new posts nothing again.
    s.refresh();
    s.refresh();
    assert_eq!(notes.posted().len(), seen);
}

#[test]
fn notification_click_opens_conversation() {
    let notes = RecordingNotifier::default();
    let mut s = state(&notes);
    s.notification_clicked("D1", None);
    s.notification_clicked("C2", Some("1700000000.000100"));
    assert_eq!(
        s.sent_commands(),
        [
            Command::OpenChannel("D1".into()),
            Command::OpenChannel("C2".into()),
            Command::OpenThread {
                channel: "C2".into(),
                ts: "1700000000.000100".into()
            },
        ]
    );
}

#[test]
fn a_due_reminder_notifies_once_and_its_click_opens_the_message() {
    let notes = RecordingNotifier::default();
    let mut s = state(&notes);
    // The demo's overdue item was due before this run: counted, not told.
    wait_state(&mut s, "the overdue item", |s| {
        s.view_state().later_due == 1 && !s.view_state().messages.is_empty()
    });
    let channel = s.view_state().selected.clone().unwrap();
    let ts = s.view_state().messages.last().unwrap().ts.clone();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    s.send(Command::SetDue {
        channel: channel.clone(),
        ts: ts.clone(),
        due: Some(now.as_secs() as i64 + 2),
    });
    wait_state(&mut s, "the reminder", |_| !notes.posted().is_empty());
    wait_state(&mut s, "its count", |s| s.view_state().later_due == 2);
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(10));
        s.refresh();
    }
    let posted = notes.posted();
    assert_eq!(posted.len(), 1, "{posted:?}");
    assert_eq!(posted[0].title, "Reminder");
    let open = |s: &mut State, target| {
        s.record_commands();
        s.notice_clicked(&posted[0].team_id, target);
        s.sent_commands().to_vec()
    };
    let opened = open(&mut s, posted[0].target());
    let link = |c: &Command| {
        matches!(c, Command::OpenLinked { channel: c, ts: Some(t), .. }
            if *c == channel && *t == ts)
    };
    assert!(opened.iter().any(link), "{opened:?}");
    let opened = open(&mut s, NoticeTarget::Later);
    let later = Command::OpenView(ViewKind::Later(LaterTab::InProgress));
    assert!(opened.contains(&later), "{opened:?}");
}

fn note(kind: NotifyKind, sound: Sound) -> Notification {
    Notification {
        title: "Ann".into(),
        body: "Ann: hi".into(),
        channel: "D1".into(),
        ts: "1.0".into(),
        in_channel: true,
        thread_ts: None,
        team_id: "TDEMO".into(),
        subtitle: None,
        kind,
        sound,
        reminder: None,
        quiet: false,
    }
}

#[test]
fn a_sound_only_note_plays_and_posts_nothing() {
    let (notes, sounds) = (RecordingNotifier::default(), RecordingPlayer::default());
    let mut s = state(&notes);
    s.set_sound_player(Arc::new(sounds.clone()));
    let quiet = Notification {
        quiet: true,
        ..note(NotifyKind::Direct, Sound::Ping)
    };
    s.deliver_notifications(&[quiet]);
    assert_eq!(sounds.played(), [Sound::Ping]);
    assert!(notes.posted().is_empty());
}

#[test]
fn ours_posts_silent_and_plays_once_for_a_burst() {
    let (notes, sounds) = (RecordingNotifier::default(), RecordingPlayer::default());
    let mut s = state(&notes);
    s.set_sound_player(Arc::new(sounds.clone()));

    s.deliver_notifications(&[note(NotifyKind::Direct, Sound::System)]);
    s.deliver_notifications(&[note(NotifyKind::Direct, Sound::None)]);
    assert_eq!(sounds.played(), []);

    s.deliver_notifications(&[note(NotifyKind::Mention, Sound::Pop)]);
    assert_eq!(sounds.played(), [Sound::Pop]);

    s.deliver_notifications(&[
        note(NotifyKind::Other, Sound::Knock),
        note(NotifyKind::Direct, Sound::Ping),
        note(NotifyKind::Mention, Sound::Chime),
    ]);
    assert_eq!(sounds.played(), [Sound::Pop, Sound::Ping]);

    // What each asks of the system: its sound only for the system default.
    let asked: Vec<bool> = notes.posted().iter().map(|n| n.system_sound()).collect();
    assert_eq!(asked, [true, false, false, false, false, false]);

    // The one that matters most decides: the system's sound alone, or none at all.
    s.deliver_notifications(&[
        note(NotifyKind::Mention, Sound::Pop),
        note(NotifyKind::Direct, Sound::System),
        note(NotifyKind::Direct, Sound::System),
    ]);
    s.deliver_notifications(&[
        note(NotifyKind::Other, Sound::System),
        note(NotifyKind::Direct, Sound::None),
    ]);
    assert_eq!(sounds.played(), [Sound::Pop, Sound::Ping]);
    let asked: Vec<bool> = notes.posted().iter().map(|n| n.system_sound()).collect();
    assert_eq!(asked[6..], [false, true, false, false, false]);
}

#[test]
fn the_taskbar_is_flashed_for_a_posted_note_while_the_window_is_away() {
    let badge = RecordingBadge::default();
    let mut rt = looking();
    rt.state.set_badge_sink(Arc::new(badge.clone()));
    rt.state
        .set_notifier(Arc::new(RecordingNotifier::default()));
    let posted = note(NotifyKind::Direct, Sound::None);
    rt.state
        .deliver_notifications(std::slice::from_ref(&posted));
    assert_eq!(badge.flashes(), 0, "the window has focus");
    rt.window_focus(false);
    settle(&mut rt);
    let quiet = Notification {
        quiet: true,
        ..posted.clone()
    };
    rt.state.deliver_notifications(&[quiet]);
    assert_eq!(badge.flashes(), 0, "nothing posted");
    rt.state.deliver_notifications(&[posted]);
    assert_eq!(badge.flashes(), 1);
}

/// The demo with its open conversation in sight.
fn looking() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    settle(&mut rt);
    rt.take_announcements();
    rt
}

/// The demo's next message into the open conversation, taken without a wake-up: its second
/// event (the first is elsewhere).
fn arrive(rt: &mut Runtime<State>) {
    let newest = |s: &State| s.view_state().messages.last().map(|m| m.ts.clone());
    let before = newest(&rt.state);
    rt.state.demo_tick();
    rt.state.demo_tick();
    wait_state(&mut rt.state, "a message", |s| newest(s) != before);
}

/// What a few wake-ups say.
fn wake(rt: &mut Runtime<State>) -> Vec<String> {
    for _ in 0..3 {
        rt.update(|s, tx| s.wake_refresh(tx, false));
    }
    rt.take_announcements().into_iter().map(|a| a.0).collect()
}

#[test]
fn an_incoming_message_is_announced_once() {
    let mut rt = looking();
    arrive(&mut rt);
    let said = wake(&mut rt);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains(": "), "{said:?}");
    assert_eq!(wake(&mut rt), Vec::<String>::new());
}

#[test]
fn the_switch_off_announces_nothing() {
    let mut rt = looking();
    press(&mut rt, Key::Command(','), Mods::CMD);
    rt.click("prefs-nav-accessibility");
    settle(&mut rt);
    rt.click("prefs-announce");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    arrive(&mut rt);
    assert_eq!(wake(&mut rt), Vec::<String>::new());
}

#[test]
fn a_waiting_message_is_not_said_in_another_workspace() {
    let mut rt = looking();
    rt.state.add_second_demo();
    arrive(&mut rt);
    press(&mut rt, Key::Command('2'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    assert_eq!(wake(&mut rt), Vec::<String>::new());
    press(&mut rt, Key::Command('1'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(wake(&mut rt), Vec::<String>::new());
}

#[test]
fn reading_takes_the_right_notifications_back() {
    let notes = RecordingNotifier::default();
    let mut s = state(&notes);
    let deadline = Instant::now() + support::scaled(Duration::from_secs(10));
    let channels = |notes: &RecordingNotifier| {
        let mut all: Vec<String> = (notes.posted().into_iter()).map(|n| n.channel).collect();
        all.sort();
        all.dedup();
        all
    };
    while channels(&notes).len() < 2 {
        assert!(
            Instant::now() < deadline,
            "two conversations never notified"
        );
        s.demo_tick();
        // Ticks must not queue up in front of what follows.
        s.settle_cores(support::scaled(Duration::from_secs(20)));
        std::thread::sleep(Duration::from_millis(10));
        s.refresh();
    }
    assert_eq!(notes.removed(), Vec::<String>::new());
    // The newest one's conversation is opened and read.
    let read = notes.posted().last().unwrap().clone();
    s.notification_clicked(&read.channel, None);
    s.send(Command::MarkRead {
        channel: read.channel.clone(),
    });
    while !notes.removed().contains(&read.id()) {
        assert!(Instant::now() < deadline, "nothing taken back");
        std::thread::sleep(Duration::from_millis(10));
        s.refresh();
    }
    let removed = notes.removed();
    for n in notes.posted() {
        if n.channel != read.channel {
            assert!(!removed.contains(&n.id()), "{}", n.channel);
        }
    }
}

#[test]
fn a_thread_on_screen_in_a_focused_window_is_reported_seen() {
    let mut rt = demo_runtime_keys();
    settle(&mut rt);
    let list = info(&rt, "message-list").expect("the list").rect;
    let shows = |ts: &String| {
        info(&rt, ts).is_some_and(|e| {
            e.rect[1] > list[1] + 60.0 && e.rect[1] + e.rect[3] < list[1] + list[3]
        })
    };
    let ts = rt.state.view_state().messages.iter().rev();
    let ts = (ts.map(|m| m.ts.clone()).find(shows)).expect("a message that shows");
    hover(&mut rt, &ts);
    click(&mut rt, &format!("reply-{ts}"));
    wait(&mut rt, "the replies", |s| {
        (s.view_state().thread.as_ref()).is_some_and(|t| t.latest_ts.is_some())
    });
    settle(&mut rt);
    let seen = |s: &State| {
        let all = s.sent_seen().iter();
        all.filter_map(|c| match c {
            Command::Notices(NoticeCommand::ThreadSeen { ts, .. }) => Some(ts.clone()),
            _ => None,
        })
        .collect::<Vec<_>>()
    };
    let latest = rt
        .state
        .view_state()
        .thread
        .as_ref()
        .unwrap()
        .latest_ts
        .clone();
    assert_eq!(seen(&rt.state).last(), latest.as_ref());
    let told = seen(&rt.state).len();
    rt.window_focus(false);
    settle(&mut rt);
    assert_eq!(seen(&rt.state).len(), told, "nothing while away");
    rt.window_focus(true);
    settle(&mut rt);
    assert_eq!(seen(&rt.state).len(), told + 1, "told again on return");
}
