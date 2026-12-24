//! Scheduled messages and the Remind me custom time (phase 7, T13). Pure time rules, then a fake
//! source with paused tokio time, no network.

mod pins_support;

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Utc};
use chrono_tz::{Europe::Brussels, Tz};
use pins_support::*;
use slack_api::ScheduledMessage;
use slack_core::*;
use std::sync::atomic::Ordering;

fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Tz> {
    Brussels.with_ymd_and_hms(y, m, d, h, min, 0).unwrap()
}

/// Each option as "label @ YYYY-MM-DD H:MM" in Brussels.
fn menu(now: DateTime<Tz>) -> Vec<String> {
    schedule_options(now, slack_core::HourClock::TwentyFour)
        .into_iter()
        .map(|o| {
            let t = Brussels.timestamp_opt(o.post_at, 0).unwrap();
            format!("{} @ {}", o.label, t.format("%Y-%m-%d %-H:%M"))
        })
        .collect()
}

// 2026-12-21 is a Monday.
#[test]
fn options_on_tuesday_morning() {
    assert_eq!(
        menu(at(2026, 12, 22, 6, 30)),
        [
            "Later today at 9:00 @ 2026-12-22 9:00",
            "Monday at 9:00 @ 2026-12-28 9:00"
        ]
    );
}

#[test]
fn options_on_tuesday_late_morning() {
    assert_eq!(
        menu(at(2026, 12, 22, 10, 0)),
        [
            "Later today at 13:00 @ 2026-12-22 13:00",
            "Monday at 9:00 @ 2026-12-28 9:00"
        ]
    );
    // From 8:00 sharp; 7:59 is still before it.
    assert!(menu(at(2026, 12, 22, 8, 0))[0].starts_with("Later today at 13:00"));
    assert!(menu(at(2026, 12, 22, 7, 59))[0].starts_with("Later today at 9:00"));
}

#[test]
fn options_on_friday_afternoon() {
    // Friday afternoon to Sunday: Monday only.
    for now in [
        at(2026, 12, 25, 15, 0),
        at(2026, 12, 26, 11, 0),
        at(2026, 12, 27, 20, 0),
    ] {
        assert_eq!(menu(now), ["Monday at 9:00 @ 2026-12-28 9:00"], "{now}");
    }
    // Friday morning still has Later today; no Tomorrow (a Saturday) before Monday.
    assert_eq!(
        menu(at(2026, 12, 25, 9, 0)),
        [
            "Later today at 13:00 @ 2026-12-25 13:00",
            "Monday at 9:00 @ 2026-12-28 9:00"
        ]
    );
    // Wednesday afternoon: Tomorrow.
    assert_eq!(
        menu(at(2026, 12, 23, 14, 0)),
        [
            "Tomorrow at 9:00 @ 2026-12-24 9:00",
            "Monday at 9:00 @ 2026-12-28 9:00"
        ]
    );
}

#[test]
fn options_on_monday() {
    assert_eq!(
        menu(at(2026, 12, 21, 7, 0)),
        [
            "Later today at 9:00 @ 2026-12-21 9:00",
            "Next Monday at 9:00 @ 2026-12-28 9:00"
        ]
    );
    assert_eq!(
        menu(at(2026, 12, 21, 15, 0)),
        [
            "Tomorrow at 9:00 @ 2026-12-22 9:00",
            "Next Monday at 9:00 @ 2026-12-28 9:00"
        ]
    );
    // The change to winter time keeps 9:00 local.
    assert_eq!(
        menu(at(2026, 10, 24, 12, 0)),
        ["Monday at 9:00 @ 2026-10-26 9:00"]
    );
}

#[test]
fn custom_time_limits() {
    let now = 1_800_000_000;
    let ok = |d: i64| validate_custom(now + d, now, Purpose::Schedule);
    assert_eq!(ok(299), Err("Pick a time at least 5 minutes from now."));
    assert_eq!(ok(300), Ok(()));
    assert_eq!(ok(120 * 86_400), Ok(()));
    assert_eq!(ok(120 * 86_400 + 1), Err("Pick a time within 120 days."));
    assert_eq!(ok(-60), Err("Pick a time at least 5 minutes from now."));
    let q = quarter_hours(slack_core::HourClock::TwentyFour);
    assert_eq!(q.len(), 96);
    assert_eq!(q[0], (0, 0, "0:00".to_string()));
    assert_eq!(q[37], (9, 15, "9:15".to_string()));
    assert_eq!(q[95], (23, 45, "23:45".to_string()));
    // The dialog starts on tomorrow at 9:00, inside the limits.
    let n = at(2026, 12, 22, 10, 0);
    let (date, time) = custom_default(n);
    assert_eq!((date.as_str(), time), ("2026-12-23", (9, 0)));
    let t = parse_custom(&date, time, n).unwrap();
    assert_eq!(validate_custom(t, n.timestamp(), Purpose::Schedule), Ok(()));
}

#[test]
fn check_custom_now_parses_and_limits() {
    let tz = Brussels;
    let (date, time) = custom_default_now(Purpose::Schedule, tz);
    let at = check_custom_now(&date, time, Purpose::Schedule, tz).unwrap();
    assert!(at > unix_now());
    // Yesterday is out of range, junk is not a date.
    assert!(check_custom_now("2020-01-01", (9, 0), Purpose::Schedule, tz).is_err());
    assert!(check_custom_now("never", (9, 0), Purpose::Remind, tz).is_err());
    // Remind starts an hour out, inside its limits.
    let (date, time) = custom_default_now(Purpose::Remind, tz);
    assert!(check_custom_now(&date, time, Purpose::Remind, tz).is_ok());
}

#[test]
fn date_labels_and_choices() {
    // Monday 2026-12-21.
    let now = at(2026, 12, 21, 10, 0);
    let day = |d: u32| NaiveDate::from_ymd_opt(2026, 12, d).unwrap();
    assert_eq!(date_label(day(21), now), "Today");
    assert_eq!(date_label(day(22), now), "Tomorrow");
    assert_eq!(date_label(day(28), now), "Monday, December 28");
    assert_eq!(date_label(day(24), now), "Thursday, December 24");
    let choices = date_choices(now);
    assert_eq!(choices.len(), 14);
    assert_eq!(choices[0], ("2026-12-21".to_string(), "Today".to_string()));
    assert_eq!(choices[13].0, "2027-01-03");
    assert_eq!(choices[13].1, "Sunday, January 3");
    // Every choice reads back through the typed field's parser.
    assert!(
        choices
            .iter()
            .all(|(t, _)| parse_custom(t, (9, 0), now).is_ok())
    );
}

#[test]
fn parse_custom_date_forms() {
    // Tuesday 2026-12-22.
    let now = at(2026, 12, 22, 10, 0);
    let day = |text: &str| -> Result<NaiveDate, &'static str> {
        let t = parse_custom(text, (9, 30), now)?;
        let d = Brussels.timestamp_opt(t, 0).unwrap();
        assert_eq!(d.format("%H:%M").to_string(), "09:30", "{text}");
        Ok(d.date_naive())
    };
    let ymd = |y, m, d| -> Result<NaiveDate, &'static str> {
        Ok(NaiveDate::from_ymd_opt(y, m, d).unwrap())
    };
    for text in [
        "2026-12-24",
        "24/12/2026",
        "24.12.2026",
        "24/12",
        "Dec 24",
        "dec 24th",
        "December 24, 2026",
        "24 Dec",
        "  24 december  ",
    ] {
        assert_eq!(day(text), ymd(2026, 12, 24), "{text}");
    }
    assert_eq!(day("today"), ymd(2026, 12, 22));
    assert_eq!(day("tomorrow"), ymd(2026, 12, 23));
    assert_eq!(day("Monday"), ymd(2026, 12, 28));
    assert_eq!(day("fri"), ymd(2026, 12, 25));
    // Today's own weekday means a week on.
    assert_eq!(day("tuesday"), ymd(2026, 12, 29));
    // A date without a year that has passed is next year's; with a year it stays.
    assert_eq!(day("Dec 1"), ymd(2027, 12, 1));
    assert_eq!(day("Dec 22"), ymd(2026, 12, 22));
    assert_eq!(day("1 Mar 2026"), ymd(2026, 3, 1));
    // Feb 29 waits for the next leap year.
    assert_eq!(day("Feb 29"), ymd(2028, 2, 29));
    for bad in [
        "",
        "someday",
        "2026-13-40",
        "32/1/2026",
        "Feb 30",
        "Dec",
        "24",
    ] {
        assert!(day(bad).is_err(), "{bad}");
    }
    // A time inside the spring clock change's gap does not exist; a bad time is refused.
    assert!(parse_custom("2027-03-28", (2, 30), now).is_err());
    assert!(parse_custom("2027-03-28", (3, 0), now).is_ok());
    assert!(parse_custom("tomorrow", (24, 0), now).is_err());
    // The label of a time: relative near, a date far.
    let t = |d: i64, h: u32| {
        (now.date_naive() + Duration::days(d))
            .and_hms_opt(h, 0, 0)
            .unwrap()
    };
    let ts = |d: i64, h: u32| Brussels.from_local_datetime(&t(d, h)).unwrap().timestamp();
    let n = now.timestamp();
    assert_eq!(
        when_label(n, ts(0, 13), Brussels, slack_core::HourClock::TwentyFour),
        "Today at 13:00"
    );
    assert_eq!(
        when_label(n, ts(1, 9), Brussels, slack_core::HourClock::TwentyFour),
        "Tomorrow at 9:00"
    );
    assert_eq!(
        when_label(n, ts(6, 9), Brussels, slack_core::HourClock::TwentyFour),
        "Monday at 9:00"
    );
    assert_eq!(
        when_label(n, ts(2, 9), Brussels, slack_core::HourClock::TwentyFour),
        "Thursday at 9:00"
    );
    assert_eq!(
        when_label(n, ts(7, 9), Brussels, slack_core::HourClock::TwentyFour),
        "Dec 29th at 9:00"
    );
}

#[test]
fn remind_custom_limits() {
    let now = 1_800_000_000;
    let ok = |d: i64| validate_custom(now + d, now, Purpose::Remind);
    assert_eq!(ok(59), Err("Pick a time at least 1 minute from now."));
    assert_eq!(ok(60), Ok(()));
    assert_eq!(ok(365 * 86_400), Ok(()));
    assert_eq!(ok(365 * 86_400 + 1), Err("Pick a time within a year."));
    // 5 minutes is fine for a reminder but not for a scheduled message.
    assert_eq!(validate_custom(now + 120, now, Purpose::Remind), Ok(()));
    assert!(validate_custom(now + 120, now, Purpose::Schedule).is_err());
    // The default is on a quarter hour, an hour or more ahead, and parses back.
    for (h, m) in [(10, 0), (10, 1), (10, 14), (10, 15), (23, 50)] {
        let n = at(2026, 12, 22, h, m);
        let (date, time) = remind_custom_default(n);
        assert_eq!(time.1 % 15, 0);
        let t = parse_custom(&date, time, n).unwrap();
        let ahead = t - n.timestamp();
        assert!((3600..3600 + 900).contains(&ahead), "{h}:{m}: {ahead}");
        assert_eq!(validate_custom(t, n.timestamp(), Purpose::Remind), Ok(()));
    }
}

fn unix_now() -> i64 {
    Utc::now().timestamp()
}

/// Tomorrow 9:00 UTC (the fake runs in UTC).
fn tomorrow_nine() -> i64 {
    let d = Utc::now().date_naive() + Duration::days(1);
    Utc.from_utc_datetime(&d.and_hms_opt(9, 0, 0).unwrap())
        .timestamp()
}

fn scheduled(id: &str, channel: &str, in_secs: i64, text: &str) -> ScheduledMessage {
    ScheduledMessage {
        id: id.into(),
        channel: channel.into(),
        post_at: unix_now() + in_secs,
        text: text.into(),
        blocks: Vec::new(),
    }
}

fn schedule(channel: &str, thread_ts: Option<&str>, text: &str, post_at: i64) -> Command {
    Command::Scheduled(ScheduledCommand::Schedule {
        channel: channel.into(),
        thread_ts: thread_ts.map(Into::into),
        text: text.into(),
        post_at,
    })
}

/// The scheduled calls so far, without list reads.
fn writes(r: &Run) -> Vec<String> {
    let log = r.s.sched_log.lock().unwrap();
    log.iter().filter(|l| *l != "list").cloned().collect()
}

/// [`start`] with every listed message recorded as top level, as this app scheduled it.
async fn start_known(s: Shared) -> Run {
    let store = slack_store::Store::open_in_memory().unwrap();
    for m in s.scheduled.lock().unwrap().iter() {
        store.put_scheduled_thread(&m.id, &m.channel, "").unwrap();
    }
    start_with(s, store).await
}

#[tokio::test(start_paused = true)]
async fn schedule_keeps_draft_until_success() {
    let s = Shared::plain();
    *s.sched_error.lock().unwrap() = Some("restricted_too_many");
    let r = start(s).await;
    r.open("C1").await;
    r.send(Command::SaveDraft {
        key: "C1".into(),
        text: "see you then".into(),
    });
    r.until(|v| v.drafts.get("C1").is_some_and(|t| t == "see you then"))
        .await;
    // Refused: the draft stays, the composer is not cleared, the toast says why.
    r.send(schedule("C1", None, "see you then", tomorrow_nine()));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Too many scheduled messages in this conversation."
    );
    assert_eq!(v.drafts.get("C1").map(String::as_str), Some("see you then"));
    assert_eq!(v.composer_cleared, None);
    assert_eq!(v.scheduled_count, 0);
    // A time out of the limits never reaches Slack.
    let before = r.s.sched_log.lock().unwrap().len();
    r.send(schedule("C1", None, "see you then", unix_now() + 10));
    r.until(|v| {
        v.toast
            .as_ref()
            .is_some_and(|t| t.text.contains("5 minutes"))
    })
    .await;
    assert_eq!(r.s.sched_log.lock().unwrap().len(), before);
    // Accepted: the draft goes.
    *r.s.sched_error.lock().unwrap() = None;
    r.send(schedule("C1", None, "see you then", tomorrow_nine()));
    let v = r.until(|v| v.composer_cleared.is_some()).await;
    assert_eq!(v.drafts.get("C1"), None);
}

#[tokio::test(start_paused = true)]
async fn schedule_success_signals_composer_clear() {
    let r = start(Shared::plain()).await;
    r.open("C1").await;
    r.send(schedule("C1", None, "a & b", tomorrow_nine()));
    let v = r.until(|v| v.composer_cleared.is_some()).await;
    let c = v.composer_cleared.clone().unwrap();
    assert_eq!((c.key.as_str(), c.text.as_str(), c.seq), ("C1", "a & b", 1));
    // Sent as Slack's text, with the toast's action opening the view.
    assert_eq!(writes(&r), ["schedule C1 a &amp; b"]);
    let t = v.toast.clone().unwrap();
    assert_eq!(
        (t.text.as_str(), t.label.as_str()),
        ("Message scheduled for tomorrow at 9:00", "See all")
    );
    assert_eq!(t.undo, Some(Command::OpenView(ViewKind::Scheduled)));
    // The counts follow the write, in all and in the open channel.
    let v = r.until(|v| v.scheduled_count == 1).await;
    assert_eq!(v.scheduled_in_channel, 1);
    // A second one is a new signal, a thread reply has the thread's composer key.
    r.send(schedule(
        "C1",
        Some("1700000100.000000"),
        "reply",
        tomorrow_nine(),
    ));
    let v = r
        .until(|v| v.composer_cleared.as_ref().is_some_and(|c| c.seq == 2))
        .await;
    assert_eq!(
        v.composer_cleared.as_ref().unwrap().key,
        "C1:1700000100.000000"
    );
    // Blank text is ignored.
    r.send(schedule("C1", None, "  ", tomorrow_nine()));
    r.settle().await;
    assert_eq!(writes(&r).len(), 2);
}

#[tokio::test(start_paused = true)]
#[ignore = "scheduling is off (#70)"]
async fn reschedule_schedules_before_deleting() {
    let s = Shared::plain();
    *s.scheduled.lock().unwrap() = vec![scheduled("Qold", "C1", 7200, "later")];
    let r = start_known(s).await;
    r.until(|v| v.scheduled_count == 1).await;
    let post_at = tomorrow_nine();
    r.send(Command::Scheduled(ScheduledCommand::Reschedule {
        channel: "C1".into(),
        id: "Qold".into(),
        post_at,
    }));
    let v = r
        .until(|v| {
            v.toast
                .as_ref()
                .is_some_and(|t| t.text.starts_with("Message rescheduled"))
        })
        .await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Message rescheduled for tomorrow at 9:00"
    );
    assert_eq!(writes(&r), ["schedule C1 later", "delete Qold"]);
    let v = r.until(|v| v.scheduled_count == 1).await;
    assert_eq!(v.scheduled_count, 1);
    // A refused schedule deletes nothing.
    let s = Shared::plain();
    *s.scheduled.lock().unwrap() = vec![scheduled("Qold", "C1", 7200, "later")];
    *s.sched_error.lock().unwrap() = Some("time_too_far");
    let r = start_known(s).await;
    r.until(|v| v.scheduled_count == 1).await;
    r.send(Command::Scheduled(ScheduledCommand::Reschedule {
        channel: "C1".into(),
        id: "Qold".into(),
        post_at,
    }));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Pick a time within 120 days."
    );
    assert_eq!(writes(&r), ["schedule C1 later"]);
    assert_eq!(v.scheduled_count, 1);
}

#[tokio::test(start_paused = true)]
#[ignore = "scheduling is off (#70)"]
async fn send_now_posts_before_deleting() {
    let s = Shared::plain();
    *s.scheduled.lock().unwrap() = vec![scheduled("Qa", "C1", 7200, "fish &amp; chips <@U1>")];
    let r = start_known(s).await;
    r.until(|v| v.scheduled_count == 1).await;
    // The post fails (the fake's default): nothing is deleted, the schedule stays.
    r.send(Command::Scheduled(ScheduledCommand::SendScheduledNow {
        channel: "C1".into(),
        id: "Qa".into(),
    }));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Could not send the message now."
    );
    assert!(writes(&r).is_empty());
    assert_eq!(r.s.posts.lock().unwrap().len(), 1);
    assert_eq!(v.scheduled_count, 1);
    assert!(v.composer_restores.is_empty());
    // A good post sends the scheduled text, then deletes.
    r.s.post_ok.store(true, Ordering::SeqCst);
    r.send(Command::Scheduled(ScheduledCommand::SendScheduledNow {
        channel: "C1".into(),
        id: "Qa".into(),
    }));
    r.until(|v| v.toast.as_ref().is_some_and(|t| t.text == "Message sent"))
        .await;
    assert_eq!(writes(&r), ["delete Qa"]);
    let v = r.until(|v| v.scheduled_count == 0).await;
    assert_eq!(v.scheduled_count, 0);
    // A refused delete after the post says so and keeps the item.
    let s = Shared::plain();
    *s.scheduled.lock().unwrap() = vec![scheduled("Qa", "C1", 7200, "hi")];
    s.sched_delete_fail.store(true, Ordering::SeqCst);
    s.post_ok.store(true, Ordering::SeqCst);
    let r = start_known(s).await;
    r.until(|v| v.scheduled_count == 1).await;
    r.send(Command::Scheduled(ScheduledCommand::SendScheduledNow {
        channel: "C1".into(),
        id: "Qa".into(),
    }));
    let v = r.until(|v| v.toast.is_some()).await;
    assert!(v.toast.as_ref().unwrap().text.starts_with("Sent, but"));
    assert_eq!(r.s.posts.lock().unwrap().len(), 1);
    assert_eq!(v.scheduled_count, 1);
}

#[tokio::test(start_paused = true)]
#[ignore = "scheduling is off (#70)"]
async fn scheduled_list_pages_and_counts_per_channel() {
    let s = Shared::plain();
    *s.scheduled.lock().unwrap() = vec![
        scheduled("Q3", "D1", 3 * 86_400, "third"),
        scheduled("Q1", "C1", 3600, "first"),
        scheduled("Q4", "C1", 4 * 86_400, "fourth"),
        scheduled("Q2", "C1", 7200, "second *bold*"),
        scheduled("Q5", "D1", 5 * 86_400, "fifth"),
    ];
    s.sched_page.store(2, Ordering::SeqCst);
    let r = start(s).await;
    // Loaded at launch, every page: 3 calls for 5 items.
    let v = r.until(|v| v.scheduled_count == 5).await;
    assert_eq!(v.scheduled_in_channel, 0);
    assert_eq!(r.s.sched_log.lock().unwrap().len(), 3);
    let v = r.open("C1").await;
    assert_eq!((v.scheduled_count, v.scheduled_in_channel), (5, 3));
    let v = r.open("D1").await;
    assert_eq!(v.scheduled_in_channel, 2);
    // The view: soonest first, labelled, loaded again on open.
    r.send(Command::OpenView(ViewKind::Scheduled));
    let v = r
        .until(|v| {
            v.view
                .as_ref()
                .and_then(|d| d.scheduled())
                .is_some_and(|s| s.status == ViewStatus::Ready && s.rows.len() == 5)
        })
        .await;
    let view = v.view.as_ref().unwrap().scheduled().unwrap();
    let ids: Vec<&str> = view.rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["Q1", "Q2", "Q3", "Q4", "Q5"]);
    assert_eq!(view.rows[0].channel_label, "#general");
    assert_eq!(view.rows[2].channel_label, "Ann");
    // Authored by you: your name, then where it goes.
    assert_eq!(view.rows[0].destination, "in #general");
    assert_eq!(view.rows[2].destination, "to Ann");
    assert_eq!(view.rows[0].author, "u0");
    assert_eq!(view.rows[0].when_label.split(" at ").count(), 2);
    // Read after "Scheduled for", as the toast does.
    assert!(
        view.rows
            .iter()
            .all(|r| !r.when_label.starts_with("Today") && !r.when_label.starts_with("Tomorrow"))
    );
    assert!(
        view.rows[1]
            .spans
            .iter()
            .any(|s| matches!(s, Span::Text { text, style } if text == "bold" && style.bold))
    );
    // Delete: the counts follow.
    r.send(Command::Scheduled(ScheduledCommand::DeleteScheduled {
        channel: "C1".into(),
        id: "Q4".into(),
    }));
    let v = r.until(|v| v.scheduled_count == 4).await;
    assert_eq!(writes(&r), ["delete Q4"]);
    assert_eq!(v.view.as_ref().unwrap().scheduled().unwrap().rows.len(), 4);
}

#[tokio::test(start_paused = true)]
#[ignore = "scheduling is off (#70)"]
async fn scheduled_top_item_only_with_count() {
    let r = start(Shared::plain()).await;
    let v = r.core.view();
    assert!(v.top_items.iter().all(|t| t.kind != ViewKind::Scheduled));
    assert!(
        !v.sidebar_order()
            .contains(&NavTarget::View(ViewKind::Scheduled))
    );
    drop(r);
    let s = Shared::plain();
    *s.scheduled.lock().unwrap() = vec![scheduled("Qa", "C1", 7200, "hi")];
    let r = start(s).await;
    let v = r.until(|v| v.scheduled_count == 1).await;
    let item = v.top_items.last().unwrap();
    assert_eq!(
        (item.kind, item.plain, item.bold),
        (ViewKind::Scheduled, 1, false)
    );
    // A normal top row: keyboard navigation walks onto it, after Later.
    let order = v.sidebar_order();
    assert_eq!(order[3], NavTarget::View(ViewKind::Scheduled));
}

#[tokio::test(start_paused = true)]
#[ignore = "scheduling is off (#70)"]
async fn scheduled_reply_keeps_thread_after_reload() {
    let path = std::env::temp_dir().join(format!("slack-core-sched-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let thread = "1700000000.000100";
    let listed = {
        let r = start_with(Shared::plain(), slack_store::Store::open(&path).unwrap()).await;
        r.send(schedule("C1", Some(thread), "in thread", tomorrow_nine()));
        r.until(|v| v.scheduled_count == 1).await;
        r.settle().await;
        let items = r.s.scheduled.lock().unwrap().clone();
        drop(r);
        items
    };
    // A restart: a new core on the same file; Slack's list carries no thread.
    let s = Shared::plain();
    *s.scheduled.lock().unwrap() = listed.clone();
    let r = start_with(s, slack_store::Store::open(&path).unwrap()).await;
    r.until(|v| v.scheduled_count == 1).await;
    r.send(Command::Scheduled(ScheduledCommand::Reschedule {
        channel: "C1".into(),
        id: listed[0].id.clone(),
        post_at: tomorrow_nine() + 3600,
    }));
    r.until(|v| {
        v.toast
            .as_ref()
            .is_some_and(|t| t.text.starts_with("Message rescheduled"))
    })
    .await;
    assert_eq!(
        *r.s.sched_threads.lock().unwrap(),
        [Some(thread.to_string())]
    );
    let _ = std::fs::remove_file(&path);
}

/// Schedules a reply in `thread`, then a load answers with a list that lacks it (Slack's list
/// lags a fresh schedule), `lag_secs` after the schedule. Then the list catches up and the
/// reply is rescheduled: returns the thread the new schedule was sent with, or the toast when
/// it was refused.
async fn thread_after_lagging_list(lag_secs: i64) -> Result<Option<String>, String> {
    let thread = "1700000000.000100";
    let r = start(Shared::plain()).await;
    r.send(schedule("C1", Some(thread), "in thread", tomorrow_nine()));
    r.until(|v| v.scheduled_count == 1).await;
    r.settle().await;
    let listed = std::mem::take(&mut *r.s.scheduled.lock().unwrap());
    slack_core::status::advance_test_clock(lag_secs);
    r.send(Command::Scheduled(ScheduledCommand::LoadScheduled));
    r.until(|v| v.scheduled_count == 0).await;
    r.settle().await;
    *r.s.scheduled.lock().unwrap() = listed.clone();
    r.send(Command::Scheduled(ScheduledCommand::LoadScheduled));
    r.until(|v| v.scheduled_count == 1).await;
    r.send(Command::Scheduled(ScheduledCommand::Reschedule {
        channel: "C1".into(),
        id: listed[0].id.clone(),
        post_at: tomorrow_nine() + 3600,
    }));
    let v = r
        .until(|v| {
            v.toast.as_ref().is_some_and(|t| {
                t.text.starts_with("Message rescheduled") || t.text.contains("in Slack")
            })
        })
        .await;
    let toast = v.toast.as_ref().unwrap().text.clone();
    if !toast.starts_with("Message rescheduled") {
        assert_eq!(r.s.sched_threads.lock().unwrap().len(), 1);
        return Err(toast);
    }
    Ok(r.s.sched_threads.lock().unwrap().last().cloned().flatten())
}

#[tokio::test(start_paused = true)]
async fn scheduled_thread_survives_lagging_list() {
    assert_eq!(
        thread_after_lagging_list(5).await,
        Ok(Some("1700000000.000100".into()))
    );
}

#[tokio::test(start_paused = true)]
async fn scheduled_thread_pruned_after_grace() {
    // Its thread is no longer known: refused, never posted top level.
    assert_eq!(
        thread_after_lagging_list(121).await,
        Err("Edit this scheduled message in Slack".into())
    );
}

#[tokio::test(start_paused = true)]
#[ignore = "scheduling is off (#70)"]
async fn scheduled_reschedule_without_thread_info_refuses() {
    let s = Shared::plain();
    *s.scheduled.lock().unwrap() = vec![scheduled("Qold", "C1", 7200, "later")];
    s.post_ok.store(true, Ordering::SeqCst);
    let r = start(s).await;
    r.until(|v| v.scheduled_count == 1).await;
    r.send(Command::Scheduled(ScheduledCommand::Reschedule {
        channel: "C1".into(),
        id: "Qold".into(),
        post_at: tomorrow_nine(),
    }));
    let v = r.until(|v| v.toast.is_some()).await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Edit this scheduled message in Slack"
    );
    // Send now refuses too: nothing posted, scheduled or deleted.
    r.send(Command::ShowToast { text: "x".into() });
    r.until(|v| v.toast.as_ref().is_some_and(|t| t.text == "x"))
        .await;
    r.send(Command::Scheduled(ScheduledCommand::SendScheduledNow {
        channel: "C1".into(),
        id: "Qold".into(),
    }));
    let v = r
        .until(|v| v.toast.as_ref().is_some_and(|t| t.text != "x"))
        .await;
    assert_eq!(
        v.toast.as_ref().unwrap().text,
        "Edit this scheduled message in Slack"
    );
    assert!(writes(&r).is_empty());
    assert!(r.s.posts.lock().unwrap().is_empty());
    assert_eq!(v.scheduled_count, 1);
}
