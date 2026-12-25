//! The notice above the box of a one-to-one DM: which one shows, and when the other person's
//! pause is read, changed and dropped. D1 is the DM with Ann (U1).

use crate::notify_support::*;
use slack_api::{DndInfo, Event, GatewayEvent, User};
use slack_core::status::advance_test_clock;
use slack_core::*;
use slack_store::Store;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Duration;

const HOUR: i64 = 3600;

/// Moves the clock to the next midday, so no end of a case is on another day.
fn midday() -> i64 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let noon = (now / (24 * HOUR) + 1) * 24 * HOUR + 12 * HOUR;
    advance_test_clock(noon - now);
    noon
}

/// Lets `secs` pass on the clock and the timers.
async fn pass(secs: i64) {
    advance_test_clock(secs);
    tokio::time::sleep(Duration::from_secs(secs as u64 + 1)).await;
}

fn snooze(end: Option<i64>) -> DndInfo {
    DndInfo {
        snooze_enabled: true,
        snooze_end: end,
        ..Default::default()
    }
}

fn window(start: i64, end: i64) -> DndInfo {
    DndInfo {
        dnd_enabled: true,
        next_start: Some(start),
        next_end: Some(end),
        ..Default::default()
    }
}

fn ann(emoji: &str, text: &str, end: i64) -> User {
    User {
        id: "U1".into(),
        name: "u1".into(),
        display_name: Some("Ann".into()),
        status_emoji: Some(emoji.into()),
        status_text: Some(text.into()),
        status_expiration: Some(end),
        ..Default::default()
    }
}

fn says(r: &Run, user: &str, info: DndInfo) {
    r.event(Event::DndUpdatedUser {
        user: user.into(),
        info,
    });
}

fn text(v: &ViewState) -> Option<&str> {
    v.dm_notice.as_ref().map(|n| n.text.as_str())
}

async fn shows(r: &Run, want: Option<&str>) {
    r.until(|v| text(v) == want).await;
    r.settle().await;
    assert_eq!(text(&r.core.view()), want);
}

fn asked(r: &Run) -> usize {
    r.s.dnd_of_calls.lock().unwrap().len()
}

/// Starts with `info` as Ann's answer and opens her DM.
async fn opened(info: Option<DndInfo>) -> Run {
    let r = start(Shared::default()).await;
    *r.s.dnd_of.lock().unwrap() = info;
    r.open("D1").await;
    r.settle().await;
    r
}

#[tokio::test(start_paused = true)]
async fn away_comes_before_a_pause_before_a_status_with_an_end() {
    let noon = midday();
    let r = opened(None).await;
    let none = DndInfo::default;
    let paused = || snooze(Some(noon + 5 * HOUR));
    let at = noon + 3 * HOUR + 1800;
    let cases = [
        (":palm_tree:", "Beach", 0, none(), Some("Ann: Beach")),
        (":palm_tree:", "", 0, none(), Some("Ann: Vacationing")),
        (
            ":face_with_thermometer:",
            "",
            at,
            paused(),
            Some("Ann: Out sick · Until 15:30"),
        ),
        (":no_entry:", " ", 0, paused(), Some("Ann: Out of office")),
        // An ended one is no status.
        (":palm_tree:", "Beach", noon - 1, none(), None),
        (
            ":calendar:",
            "In a meeting",
            at,
            paused(),
            Some("Ann has paused notifications until 17:00"),
        ),
        (
            ":calendar:",
            "In a meeting",
            at,
            none(),
            Some("Ann: In a meeting · Until 15:30"),
        ),
        (":calendar:", "", at, none(), Some("Ann: Until 15:30")),
        (":calendar:", "In a meeting", 0, none(), None),
        (
            "",
            "",
            0,
            snooze(None),
            Some("Ann has paused notifications"),
        ),
        // Both a pause and the schedule: until the last one ends.
        (
            "",
            "",
            0,
            DndInfo {
                snooze_enabled: true,
                snooze_end: Some(noon + HOUR),
                ..window(noon - HOUR, noon + 2 * HOUR)
            },
            Some("Ann has paused notifications until 14:00"),
        ),
        (
            "",
            "",
            0,
            DndInfo {
                dnd_enabled: false,
                ..window(noon - HOUR, noon + HOUR)
            },
            None,
        ),
        ("", "", 0, snooze(Some(noon - 1)), None),
        (
            "",
            "",
            0,
            snooze(Some(noon + 24 * HOUR)),
            Some("Ann has paused notifications until tomorrow at 12:00"),
        ),
    ];
    for (emoji, status, end, info, want) in cases {
        r.event(Event::UserChange(ann(emoji, status, end)));
        says(&r, "U1", info);
        r.settle().await;
        assert_eq!(text(&r.core.view()), want, "{emoji} {status:?} {end}");
    }
    r.event(Event::UserChange(ann(":palm_tree:", "Beach", 0)));
    shows(&r, Some("Ann: Beach")).await;
    r.event(Event::UserChange(User {
        deleted: true,
        ..ann(":palm_tree:", "Beach", 0)
    }));
    shows(&r, None).await;
    r.event(Event::UserChange(User {
        is_bot: true,
        ..ann(":palm_tree:", "Beach", 0)
    }));
    r.settle().await;
    assert_eq!(text(&r.core.view()), None);
}

#[tokio::test(start_paused = true)]
async fn only_a_dm_with_one_person_is_asked_after() {
    let r = opened(Some(snooze(None))).await;
    shows(&r, Some("Ann has paused notifications")).await;
    for other in ["C1", "G1"] {
        r.open(other).await;
        shows(&r, None).await;
    }
    assert_eq!(*r.s.dnd_of_calls.lock().unwrap(), ["U1"]);
}

#[tokio::test(start_paused = true)]
async fn a_window_shows_from_its_start_to_its_end() {
    let noon = midday();
    let r = opened(Some(window(noon + HOUR, noon + 2 * HOUR))).await;
    shows(&r, None).await;
    pass(HOUR).await;
    shows(&r, Some("Ann has paused notifications until 14:00")).await;
    pass(HOUR).await;
    shows(&r, None).await;
    assert_eq!(asked(&r), 1, "the end reads nothing");
}

#[tokio::test(start_paused = true)]
async fn an_event_beats_the_answer_on_its_way() {
    let r = start(Shared::default()).await;
    *r.s.dnd_of.lock().unwrap() = Some(snooze(None));
    r.s.hold_dnd_of.store(true, SeqCst);
    r.open("D1").await;
    r.when(|s| s.dnd_of_calls.lock().unwrap().len() == 1).await;
    says(&r, "U1", DndInfo::default());
    r.settle().await;
    r.s.release_dnd_of.notify_one();
    r.settle().await;
    assert_eq!(text(&r.core.view()), None);
}

#[tokio::test(start_paused = true)]
async fn an_answer_for_a_dm_left_meanwhile_is_dropped() {
    let r = start(Shared::default()).await;
    *r.s.dnd_of.lock().unwrap() = Some(snooze(None));
    r.s.hold_dnd_of.store(true, SeqCst);
    r.open("D1").await;
    r.when(|s| s.dnd_of_calls.lock().unwrap().len() == 1).await;
    r.open("C1").await;
    // Back in the DM: only its new question counts, and that one fails.
    *r.s.dnd_of.lock().unwrap() = None;
    r.open("D1").await;
    r.when(|s| s.dnd_of_calls.lock().unwrap().len() == 2).await;
    r.s.release_dnd_of.notify_waiters();
    r.settle().await;
    assert_eq!(text(&r.core.view()), None);
}

#[tokio::test(start_paused = true)]
async fn a_failed_read_says_nothing_and_an_event_still_counts() {
    let r = opened(None).await;
    let v = r.core.view();
    assert_eq!((text(&v), &v.toast), (None, &None));
    says(&r, "U1", snooze(None));
    shows(&r, Some("Ann has paused notifications")).await;
    says(&r, "U1", DndInfo::default());
    shows(&r, None).await;
    assert_eq!(asked(&r), 1);
}

#[tokio::test(start_paused = true)]
async fn an_event_of_someone_else_changes_nothing() {
    let r = opened(Some(snooze(None))).await;
    shows(&r, Some("Ann has paused notifications")).await;
    let before = r.core.view();
    says(&r, "U2", DndInfo::default());
    r.settle().await;
    assert!(std::sync::Arc::ptr_eq(&before, &r.core.view()), "published");
}

#[tokio::test(start_paused = true)]
async fn a_reconnect_reads_the_open_dm_once() {
    let r = opened(None).await;
    assert_eq!(asked(&r), 1, "the first connection reads nothing more");
    *r.s.dnd_of.lock().unwrap() = Some(snooze(None));
    r.reconnect();
    shows(&r, Some("Ann has paused notifications")).await;
    assert_eq!(asked(&r), 2);
    r.open("C1").await;
    r.reconnect();
    r.settle().await;
    assert_eq!(asked(&r), 2);
}

#[tokio::test(start_paused = true)]
async fn the_first_connection_reads_again_only_after_a_failed_read() {
    for answer in [None, Some(DndInfo::default())] {
        let failed = answer.is_none();
        let r = start_offline(Shared::default(), Store::open_in_memory().unwrap()).await;
        *r.s.dnd_of.lock().unwrap() = answer;
        r.open("D1").await;
        r.settle().await;
        assert_eq!(asked(&r), 1);
        *r.s.dnd_of.lock().unwrap() = Some(snooze(None));
        r.gateway(GatewayEvent::Connected);
        r.settle().await;
        assert_eq!(asked(&r), 1 + usize::from(failed), "failed: {failed}");
        let paused = failed.then_some("Ann has paused notifications");
        assert_eq!(text(&r.core.view()), paused);
    }
}

/// Midnight and the clock change the words of a pause, not which one it is.
#[tokio::test(start_paused = true)]
async fn the_words_of_a_notice_change_and_what_it_is_about_does_not() {
    let noon = midday();
    let r = opened(Some(snooze(Some(noon + 24 * HOUR)))).await;
    shows(
        &r,
        Some("Ann has paused notifications until tomorrow at 12:00"),
    )
    .await;
    let about = |r: &Run| r.core.view().dm_notice.clone().map(|n| n.about);
    let first = about(&r);
    pass(13 * HOUR).await;
    r.send(Command::SetDisplay(Display {
        clock: HourClock::Twelve,
        ..Default::default()
    }));
    shows(&r, Some("Ann has paused notifications until 12:00 PM")).await;
    assert_eq!(about(&r), first);
    says(&r, "U1", snooze(Some(noon + 25 * HOUR)));
    r.settle().await;
    assert_ne!(about(&r), first);
}
