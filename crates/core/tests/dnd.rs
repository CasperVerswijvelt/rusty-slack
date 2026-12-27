//! Do Not Disturb (phase 8 T10b, D11): the schedule prefs and their math in the user's zone,
//! snoozes, the pause menu, `dnd.info` at sync, `dnd_updated`, the commands and `/dnd`. Pure
//! functions with fixed times, and the shared fake source with paused tokio time. No network.

mod notify_support;

use chrono::TimeZone;
use chrono_tz::Tz;
use notify_support::*;
use serde_json::{Value, json};
use slack_api::{DndInfo, Event};
use slack_core::*;

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// Local wall clock `y-mo-d h:mi` in `tz` as unix seconds.
fn at(tz: Tz, y: i32, mo: u32, d: u32, h: u32, mi: u32) -> i64 {
    tz.with_ymd_and_hms(y, mo, d, h, mi, 0)
        .single()
        .unwrap()
        .timestamp()
}

const BRU: Tz = chrono_tz::Europe::Brussels;

/// Every day, Do Not Disturb from 22:00 to 08:00.
fn nightly() -> DndSchedule {
    DndSchedule {
        enabled: true,
        days: Days::Every,
        start: (22, 0),
        end: (8, 0),
        ..Default::default()
    }
}

fn schedule_of(pairs: &[(&str, Value)]) -> DndSchedule {
    let mut s = DndSchedule::default();
    for (name, value) in pairs {
        assert!(s.apply(name, value), "{name}");
    }
    s
}

#[test]
fn schedule_hour_parses_unpadded() {
    let s = schedule_of(&[
        ("dnd_enabled", json!(true)),
        ("dnd_start_hour", json!("22:00")),
        ("dnd_end_hour", json!("8:00")),
    ]);
    assert!(s.enabled);
    assert_eq!((s.start, s.end), ((22, 0), (8, 0)));
    let mut s = s;
    assert!(s.apply("dnd_end_hour", &json!("08:30")));
    assert_eq!(s.end, (8, 30));
    assert!(s.apply("dnd_start_hour", &json!("24:00")));
    assert_eq!(s.start, (24, 0));
    assert!(s.apply("dnd_enabled", &json!("false")));
    assert!(!s.enabled);
    // Unreadable values change nothing; other prefs are not schedule prefs.
    let before = s.clone();
    for (name, v) in [
        ("dnd_start_hour", json!("25:00")),
        ("dnd_start_hour", json!("9:75")),
        ("dnd_end_hour", json!("soon")),
        ("dnd_days", json!("fortnightly")),
        ("dnd_enabled_funday", json!("all_day")),
        ("mute_sounds", json!(true)),
    ] {
        assert!(!s.apply(name, &v), "{name} {v}");
    }
    assert_eq!(s, before);
}

#[test]
fn schedule_weekdays_and_custom_days() {
    let tz = BRU;
    let weekdays = DndSchedule {
        days: Days::Weekdays,
        ..nightly()
    };
    // 2026-05-16 is a Saturday.
    assert!(weekdays.active(at(tz, 2026, 5, 16, 12, 0), tz));
    assert!(weekdays.active(at(tz, 2026, 5, 17, 12, 0), tz));
    assert!(!weekdays.active(at(tz, 2026, 5, 18, 12, 0), tz));
    assert!(weekdays.active(at(tz, 2026, 5, 18, 7, 59), tz));
    assert!(!weekdays.active(at(tz, 2026, 5, 18, 8, 0), tz));
    assert!(weekdays.active(at(tz, 2026, 5, 22, 22, 0), tz));
    // Custom: Monday 17:00 to 09:00, Tuesday held all day, Wednesday never held; the rest
    // keep their defaults.
    let custom = schedule_of(&[
        ("dnd_enabled", json!(true)),
        ("dnd_days", json!("custom")),
        ("dnd_enabled_monday", json!("partial")),
        ("dnd_before_monday", json!("9:00")),
        ("dnd_after_monday", json!("17:00")),
        ("dnd_enabled_tuesday", json!("all_day")),
        ("dnd_enabled_wednesday", json!("disabled")),
    ]);
    assert_eq!(custom.days, Days::Custom);
    assert_eq!(
        custom.week[0],
        DaySchedule {
            mode: DayMode::Partial,
            start: (17, 0),
            end: (9, 0),
        }
    );
    let mon = |h, m| at(tz, 2026, 5, 18, h, m);
    assert!(custom.active(mon(8, 59), tz));
    assert!(!custom.active(mon(9, 0), tz));
    assert!(!custom.active(mon(16, 59), tz));
    assert!(custom.active(mon(17, 0), tz));
    assert!(custom.active(at(tz, 2026, 5, 19, 12, 0), tz));
    assert!(!custom.active(at(tz, 2026, 5, 20, 3, 0), tz));
    assert!(!custom.active(at(tz, 2026, 5, 20, 23, 0), tz));
    // The per day prefs before `dnd_days` (Slack's alphabetical order) are kept.
    let late = schedule_of(&[
        ("dnd_enabled_tuesday", json!("all_day")),
        ("dnd_days", json!("custom")),
        ("dnd_enabled", json!(true)),
    ]);
    assert_eq!(late.week[1].mode, DayMode::AllDay);
    assert!(late.active(at(tz, 2026, 5, 19, 12, 0), tz));
    // Every day and weekdays read their names.
    assert_eq!(
        schedule_of(&[("dnd_days", json!("everyday"))]).days,
        Days::Every
    );
    assert_eq!(
        schedule_of(&[("dnd_days", json!("weekdays"))]).days,
        Days::Weekdays
    );
    // A schedule that is off never holds.
    let off = DndSchedule {
        enabled: false,
        ..weekdays
    };
    assert!(!off.active(at(tz, 2026, 5, 16, 12, 0), tz));
}

#[test]
fn schedule_window_crosses_midnight() {
    let tz = chrono_tz::UTC;
    let s = nightly();
    let day = |h, m| at(tz, 2026, 5, 20, h, m);
    assert!(s.active(day(23, 0), tz));
    assert!(s.active(day(0, 0), tz));
    assert!(s.active(day(7, 59), tz));
    assert!(!s.active(day(8, 0), tz));
    assert!(!s.active(day(21, 59), tz));
    assert!(s.active(day(22, 0), tz));
    // A window inside one day.
    let nap = DndSchedule {
        start: (13, 0),
        end: (14, 30),
        ..nightly()
    };
    assert!(nap.active(day(13, 0), tz));
    assert!(nap.active(day(14, 29), tz));
    assert!(!nap.active(day(14, 30), tz));
    assert!(!nap.active(day(23, 0), tz));
    // Midnight as either end.
    let to_midnight = DndSchedule {
        start: (18, 0),
        end: (0, 0),
        ..nightly()
    };
    assert!(to_midnight.active(day(23, 59), tz));
    assert!(!to_midnight.active(day(0, 1), tz));
    let end_of_day = DndSchedule {
        start: (18, 0),
        end: (24, 0),
        ..nightly()
    };
    assert!(end_of_day.active(day(23, 59), tz));
    assert!(!end_of_day.active(day(0, 1), tz));
    // The same start and end hold nothing.
    let none = DndSchedule {
        start: (9, 0),
        end: (9, 0),
        ..nightly()
    };
    assert!(!none.active(day(9, 0), tz));
}

#[test]
fn dnd_active_in_schedule_and_snooze() {
    let tz = chrono_tz::UTC;
    let noon = at(tz, 2026, 5, 20, 12, 0);
    let night = at(tz, 2026, 5, 20, 23, 0);
    let mut d = DndState {
        schedule: Some(nightly()),
        ..Default::default()
    };
    assert!(!d.active(noon, tz));
    assert!(d.active(night, tz));
    assert_eq!(
        d.paused_label(noon, tz, slack_core::HourClock::TwentyFour),
        None
    );
    // A snooze holds until its end.
    d.snooze_until = Some(noon + 1800);
    assert!(d.active(noon, tz));
    assert!(!d.active(noon + 1800, tz));
    assert_eq!(
        d.paused_label(noon, tz, slack_core::HourClock::TwentyFour)
            .as_deref(),
        Some("Notifications paused until 12:30")
    );
    assert_eq!(
        d.paused_label(noon + 1800, tz, slack_core::HourClock::TwentyFour),
        None
    );
    d.snooze_until = Some(at(tz, 2026, 5, 21, 9, 0));
    assert_eq!(
        d.paused_label(noon, tz, slack_core::HourClock::TwentyFour)
            .as_deref(),
        Some("Notifications paused until tomorrow at 9:00")
    );
    d.snooze_until = Some(at(tz, 2026, 5, 25, 9, 0));
    assert_eq!(
        d.paused_label(noon, tz, slack_core::HourClock::TwentyFour)
            .as_deref(),
        Some("Notifications paused until Monday at 9:00")
    );
    d.snooze_until = Some(at(tz, 2026, 6, 24, 9, 0));
    assert_eq!(
        d.paused_label(noon, tz, slack_core::HourClock::TwentyFour)
            .as_deref(),
        Some("Notifications paused until Jun 24 at 9:00")
    );
    // Before the schedule prefs were read, `dnd.info`'s next window decides.
    let mut d = DndState::default();
    d.take_info(&DndInfo {
        dnd_enabled: true,
        next_start: Some(noon - 60),
        next_end: Some(noon + 60),
        ..Default::default()
    });
    assert!(d.active(noon, tz));
    assert!(!d.active(noon + 60, tz));
    d.schedule = Some(nightly());
    assert!(!d.active(noon, tz));
}

#[test]
fn dnd_active_across_dst() {
    let tz = BRU;
    let s = nightly();
    // 2026-03-29: clocks go from 02:00 to 03:00 (UTC+1 to UTC+2).
    let utc = |h, m| at(chrono_tz::UTC, 2026, 3, 29, h, m);
    assert!(s.active(utc(5, 59), tz), "07:59 local");
    assert!(
        !s.active(utc(6, 0), tz),
        "08:00 local, 07:00 at the winter offset"
    );
    assert!(s.active(utc(20, 0), tz), "22:00 local");
    assert!(!s.active(utc(19, 59), tz));
    // 2026-10-25: clocks go from 03:00 back to 02:00.
    let utc = |h, m| at(chrono_tz::UTC, 2026, 10, 25, h, m);
    assert!(s.active(utc(6, 59), tz), "07:59 local");
    assert!(!s.active(utc(7, 0), tz), "08:00 local");
    assert!(s.active(utc(21, 0), tz), "22:00 local");
    assert!(!s.active(utc(20, 59), tz));
}

#[test]
fn snooze_indefinite() {
    let tz = chrono_tz::UTC;
    let t = at(tz, 2026, 5, 20, 12, 0);
    let mut d = DndState::default();
    d.take_info(&DndInfo {
        snooze_enabled: true,
        ..Default::default()
    });
    assert!(d.snooze_indefinite);
    assert_eq!(d.snooze_until, None);
    assert!(d.active(t, tz));
    assert!(d.active(t + 400 * 86_400, tz));
    assert_eq!(
        d.paused_label(t, tz, slack_core::HourClock::TwentyFour)
            .as_deref(),
        Some("Notifications paused")
    );
    assert_eq!(
        d.menu(t, tz, slack_core::HourClock::TwentyFour)
            .paused_until_label,
        d.paused_label(t, tz, slack_core::HourClock::TwentyFour)
    );
    // A status without a snooze ends it.
    d.take_info(&DndInfo::default());
    assert!(!d.snooze_indefinite);
    assert!(!d.active(t, tz));
    assert_eq!(
        d.menu(t, tz, slack_core::HourClock::TwentyFour)
            .paused_until_label,
        None
    );
}

#[test]
fn pause_options_until_tomorrow_and_next_week() {
    let tz = BRU;
    // Wednesday 2026-05-20 14:10.
    let now = at(tz, 2026, 5, 20, 14, 10);
    let opts = pause_options(now, tz, Some(&nightly()));
    let labels: Vec<&str> = opts.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(
        labels,
        [
            "30 minutes",
            "1 hour",
            "2 hours",
            "Until tomorrow",
            "Until next week",
            "Custom"
        ]
    );
    let until: Vec<Option<i64>> = opts
        .iter()
        .map(|o| end(o, now, tz, Some(&nightly())))
        .collect();
    assert_eq!(
        until,
        [
            Some(now + 1800),
            Some(now + 3600),
            Some(now + 7200),
            Some(at(tz, 2026, 5, 21, 8, 0)),
            Some(at(tz, 2026, 5, 25, 8, 0)),
            None
        ]
    );
    // No schedule, or one that is off: 09:00.
    let off = DndSchedule {
        enabled: false,
        ..nightly()
    };
    for schedule in [None, Some(&off)] {
        let opts = pause_options(now, tz, schedule);
        let end = |i: usize| end(&opts[i], now, tz, schedule);
        assert_eq!(end(3), Some(at(tz, 2026, 5, 21, 9, 0)));
        assert_eq!(end(4), Some(at(tz, 2026, 5, 25, 9, 0)));
    }
    // On a Monday, next week is the Monday after; a custom day uses its own end.
    let mut custom = DndSchedule {
        days: Days::Custom,
        ..nightly()
    };
    custom.week[0].end = (7, 30);
    custom.week[1].end = (10, 0);
    let monday = at(tz, 2026, 5, 18, 23, 0);
    let opts = pause_options(monday, tz, Some(&custom));
    assert_eq!(
        end(&opts[3], monday, tz, Some(&custom)),
        Some(at(tz, 2026, 5, 19, 10, 0))
    );
    assert_eq!(
        end(&opts[4], monday, tz, Some(&custom)),
        Some(at(tz, 2026, 5, 25, 7, 30))
    );
    // Across the spring clock change the times stay on the wall clock.
    let sat = at(tz, 2026, 3, 28, 20, 0);
    let opts = pause_options(sat, tz, Some(&nightly()));
    let e = end(&opts[3], sat, tz, Some(&nightly()));
    assert_eq!(e, Some(at(tz, 2026, 3, 29, 8, 0)));
    assert_eq!(e.unwrap() - sat, 11 * 3600);
}

#[test]
fn schedule_to_prefs_round_trips() {
    let mut s = DndSchedule {
        days: Days::Custom,
        start: (21, 30),
        end: (7, 0),
        ..nightly()
    };
    s.week[2] = DaySchedule {
        mode: DayMode::AllDay,
        start: (18, 0),
        end: (9, 30),
    };
    s.week[6].mode = DayMode::Disabled;
    let prefs = s.to_prefs();
    assert_eq!(prefs["dnd_enabled"], json!(true));
    assert_eq!(prefs["dnd_start_hour"], json!("21:30"));
    assert_eq!(prefs["dnd_end_hour"], json!("7:00"));
    assert_eq!(prefs["dnd_days"], json!("custom"));
    assert_eq!(prefs["dnd_enabled_wednesday"], json!("all_day"));
    assert_eq!(prefs["dnd_after_wednesday"], json!("18:00"));
    assert_eq!(prefs["dnd_before_wednesday"], json!("9:30"));
    assert_eq!(prefs["dnd_enabled_sunday"], json!("disabled"));
    assert_eq!(DndSchedule::from_prefs(&prefs), Some(s.clone()));
    for days in [Days::Every, Days::Weekdays] {
        let s = DndSchedule { days, ..s.clone() };
        assert_eq!(DndSchedule::from_prefs(&s.to_prefs()), Some(s));
    }
    let off = DndSchedule {
        enabled: false,
        ..nightly()
    };
    assert_eq!(DndSchedule::from_prefs(&off.to_prefs()), Some(off));
    // Prefs without a schedule pref are no schedule.
    assert_eq!(
        DndSchedule::from_prefs(&prefs_of(&[("mute_sounds", json!(true))])),
        None
    );
    // The editor's times: half hours, midnight first.
    let times = half_hours(slack_core::HourClock::TwentyFour);
    assert_eq!(times.len(), 48);
    assert_eq!(times[0], (0, 0, "Midnight".to_string()));
    assert_eq!(times[17], (8, 30, "8:30".to_string()));
    assert_eq!(times[47], (23, 30, "23:30".to_string()));
}

fn prefs_of(pairs: &[(&str, Value)]) -> serde_json::Map<String, Value> {
    prefs(pairs)
}

/// A pause row's end at `now`, as core works it out when the row is sent.
fn end(o: &PauseOption, now: i64, tz: Tz, schedule: Option<&DndSchedule>) -> Option<i64> {
    o.kind.and_then(|k| k.resolve(now, tz, schedule))
}

#[test]
fn snooze_minutes_round_up() {
    assert_eq!(snooze_minutes(1000, 1060), 1);
    assert_eq!(snooze_minutes(1000, 1061), 2);
    assert_eq!(snooze_minutes(1000, 1001), 1);
    assert_eq!(snooze_minutes(1000, 900), 1);
    assert_eq!(snooze_minutes(0, 1800), 30);
}

#[tokio::test(start_paused = true)]
async fn snooze_rounds_minutes_up() {
    let r = start(Shared::default()).await;
    assert!(!r.core.view().dnd_badge);
    r.send(Command::Snooze {
        pause: PauseFor::At(now() + 90),
    });
    let v = r.until(|v| v.dnd_badge).await;
    assert!(
        v.dnd_menu
            .paused_until_label
            .as_deref()
            .is_some_and(|l| l.starts_with("Notifications paused until ")),
        "{:?}",
        v.dnd_menu
    );
    r.settle().await;
    assert_eq!(r.s.writes(), ["snooze 2"]);
    r.send(Command::EndSnooze);
    let v = r.until(|v| !v.dnd_badge).await;
    assert_eq!(v.dnd_menu.paused_until_label, None);
    assert_eq!(v.dnd_menu.options.len(), 6);
    r.settle().await;
    assert_eq!(r.s.writes(), ["snooze 2", "end snooze"]);
    // A refusal puts the pause back off with a toast.
    *r.s.write_error.lock().unwrap() = Some("snooze_failed");
    r.send(Command::Snooze {
        pause: PauseFor::At(now() + 3600),
    });
    r.settle().await;
    let v = r.core.view();
    assert!(!v.dnd_badge);
    assert_eq!(
        v.toast.as_ref().map(|t| t.text.as_str()),
        Some("Couldn't pause notifications. Slack returned an error (snooze_failed).")
    );
}

#[tokio::test(start_paused = true)]
async fn late_set_snooze_after_resume_stays_resumed() {
    let r = start(Shared::default()).await;
    // The pause's `dnd.setSnooze` hangs; Resume goes through meanwhile.
    r.s.hold.store(true, std::sync::atomic::Ordering::SeqCst);
    r.send(Command::Snooze {
        pause: PauseFor::At(now() + 3600),
    });
    r.until(|v| v.dnd_badge).await;
    r.settle().await;
    r.s.hold.store(false, std::sync::atomic::Ordering::SeqCst);
    r.send(Command::EndSnooze);
    r.until(|v| !v.dnd_badge).await;
    r.settle().await;
    // The pause's answer arrives last: notifications stay resumed.
    r.s.release.notify_one();
    r.settle().await;
    assert_eq!(r.s.writes(), ["snooze 60", "end snooze"]);
    let v = r.core.view();
    assert!(!v.dnd_badge);
    assert_eq!(v.dnd_menu.paused_until_label, None);
}

#[tokio::test(start_paused = true)]
async fn dnd_updated_sets_snooze() {
    let s = Shared::default();
    *s.dnd.lock().unwrap() = Some(DndInfo::default());
    let r = start(s).await;
    // `dnd.info` once per sync and once per connection.
    let calls = || r.s.dnd_calls.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(calls(), 2);
    r.reconnect();
    r.settle().await;
    assert_eq!(calls(), 3);
    r.event(Event::DndUpdated(DndInfo {
        snooze_enabled: true,
        snooze_end: Some(now() + 3600),
        ..Default::default()
    }));
    let v = r.until(|v| v.dnd_badge).await;
    assert!(v.dnd_menu.paused_until_label.is_some());
    r.event(Event::DndUpdated(DndInfo::default()));
    let v = r.until(|v| !v.dnd_badge).await;
    assert_eq!(v.dnd_menu.paused_until_label, None);
}

/// The answer to `dnd.info` was given before the pause or resume: it does not undo it.
#[tokio::test(start_paused = true)]
async fn an_overtaken_dnd_info_keeps_the_pause_and_the_resume() {
    let later = |hours: i64| PauseFor::At(now() + hours * 3600);
    for (cmd, paused) in [
        (Command::Snooze { pause: later(4) }, true),
        (Command::EndSnooze, false),
    ] {
        let s = Shared::default();
        *s.dnd.lock().unwrap() = Some(DndInfo {
            snooze_enabled: !paused,
            snooze_end: (!paused).then(|| now() + 3600),
            ..Default::default()
        });
        let r = start(s).await;
        r.until(|v| v.dnd_badge != paused).await;
        r.s.hold_dnd
            .store(true, std::sync::atomic::Ordering::SeqCst);
        r.reconnect();
        r.settle().await;
        r.send(cmd);
        r.settle().await;
        assert_eq!(r.core.view().dnd_badge, paused);
        r.s.release_dnd.notify_waiters();
        r.settle().await;
        assert_eq!(r.core.view().dnd_badge, paused);
    }
}

#[tokio::test(start_paused = true)]
async fn notify_none_while_dnd() {
    let s = Shared::default();
    *s.dnd.lock().unwrap() = Some(DndInfo {
        snooze_enabled: true,
        snooze_end: Some(now() + 3600),
        ..Default::default()
    });
    let r = start(s).await;
    r.until(|v| v.dnd_badge).await;
    r.say("D1", "U1", "held");
    assert!(r.notified().await.is_empty());
    r.send(Command::EndSnooze);
    r.until(|v| !v.dnd_badge).await;
    r.say("D1", "U1", "heard");
    assert_eq!(r.notified().await, ["Ann: heard"]);
    // The schedule holds them too: a window around now, every day, in your zone (UTC here).
    let t = chrono::Utc::now();
    use chrono::Timelike;
    let h = t.hour();
    let hour = |h: u32| json!(format!("{}:00", h % 24));
    r.pref("dnd_days", json!("everyday"));
    r.pref("dnd_start_hour", hour(h));
    r.pref("dnd_end_hour", hour(h + 2));
    r.pref("dnd_enabled", json!(true));
    r.until(|v| v.dnd_badge && v.notify_pane.schedule.enabled)
        .await;
    r.say("D1", "U1", "scheduled");
    assert!(r.notified().await.is_empty());
}

#[tokio::test(start_paused = true)]
async fn set_schedule_writes_prefs_and_rereads() {
    let r = start(Shared::default()).await;
    let calls = r.s.prefs_calls.lock().unwrap().len();
    let s = DndSchedule {
        days: Days::Weekdays,
        ..nightly()
    };
    // The 12-hour clock changes labels only: what is saved stays 24-hour.
    r.send(Command::SetDisplay(slack_core::Display {
        clock: slack_core::HourClock::Twelve,
        ..Default::default()
    }));
    r.send(Command::SetSchedule(s.clone()));
    let v = r.until(|v| v.notify_pane.schedule == s).await;
    assert_eq!(v.notify_pane.schedule.days, Days::Weekdays);
    r.settle().await;
    let writes = r.s.writes();
    assert_eq!(writes.len(), 1);
    let sent: serde_json::Map<String, Value> =
        serde_json::from_str(writes[0].strip_prefix("prefs ").unwrap()).unwrap();
    assert_eq!(sent, s.to_prefs());
    assert_eq!(sent["dnd_start_hour"], json!("22:00"));
    let hours = &v.notify_pane.schedule_view.hours.as_ref().unwrap();
    assert_eq!(hours.from.label, "8:00 AM");
    assert_eq!(r.s.prefs_calls.lock().unwrap().len(), calls + 1);
    // A refusal puts the old schedule back.
    *r.s.write_error.lock().unwrap() = Some("invalid_prefs");
    r.send(Command::SetSchedule(DndSchedule {
        enabled: false,
        ..s.clone()
    }));
    r.settle().await;
    assert_eq!(r.core.view().notify_pane.schedule, s);
}

#[tokio::test(start_paused = true)]
async fn slash_dnd_goes_through_snooze() {
    let r = start(Shared::default()).await;
    r.open("C1").await;
    let typed = |s: &str| Doc {
        blocks: vec![DocBlock::Paragraph(vec![Inline::Text {
            text: s.into(),
            style: Style::default(),
        }])],
    };
    r.send(Command::RunSlash {
        conversation: "C1".into(),
        thread: None,
        doc: typed("/dnd 30 minutes"),
    });
    r.until(|v| v.dnd_badge).await;
    r.settle().await;
    r.send(Command::RunSlash {
        conversation: "C1".into(),
        thread: None,
        doc: typed("/dnd off"),
    });
    r.until(|v| !v.dnd_badge).await;
    r.settle().await;
    assert_eq!(r.s.writes(), ["snooze 30", "end snooze"]);
}

#[tokio::test(start_paused = true)]
async fn pause_resolves_end_at_command_time() {
    let r = start(Shared::default()).await;
    let v = r.core.view();
    let thirty = v.dnd_menu.options[0].kind.expect("30 minutes row");
    assert_eq!(thirty, PauseFor::Minutes(30));
    // The view stays as published while the clock moves on.
    slack_core::status::advance_test_clock(40 * 60);
    r.send(Command::Snooze { pause: thirty });
    r.settle().await;
    assert_eq!(r.s.writes(), ["snooze 30"]);
}

#[test]
fn schedule_time_label_off_grid() {
    assert_eq!(
        time_label((0, 0), slack_core::HourClock::TwentyFour),
        "Midnight"
    );
    assert_eq!(
        time_label((24, 0), slack_core::HourClock::TwentyFour),
        "Midnight"
    );
    assert_eq!(
        time_label((9, 15), slack_core::HourClock::TwentyFour),
        "9:15"
    );
    let v = DndSchedule {
        enabled: true,
        end: (9, 15),
        ..DndSchedule::default()
    }
    .view(slack_core::HourClock::TwentyFour);
    let hours = v.hours.unwrap();
    assert_eq!(hours.from.label, "9:15");
    let checked: Vec<_> = hours.from.options.iter().filter(|c| c.checked).collect();
    assert_eq!(checked.len(), 1);
    assert_eq!(checked[0].value, (9, 15));
    // In order, between 9:00 and 9:30; the grid stays whole.
    let at = hours.from.options.iter().position(|c| c.checked).unwrap();
    assert_eq!(hours.from.options[at - 1].value, (9, 0));
    assert_eq!(hours.from.options[at + 1].value, (9, 30));
    assert_eq!(hours.from.options.len(), 49);
    // On the grid: no extra row.
    assert_eq!(hours.to.options.len(), 48);
}

#[test]
fn notify_pane_schedule_options() {
    let off = DndSchedule::default().view(slack_core::HourClock::TwentyFour);
    assert_eq!(off.days_label, "Any time");
    assert!(off.hours.is_none() && off.custom_days.is_empty());
    let labels: Vec<_> = off.days_options.iter().map(|c| c.label.as_str()).collect();
    assert_eq!(labels, ["Any time", "Every day", "Weekdays", "Custom"]);
    assert!(off.days_options[0].checked && !off.days_options[1].checked);
    assert_eq!(off.days_options[0].value, (false, Days::Every));

    let weekdays = DndSchedule {
        enabled: true,
        days: Days::Weekdays,
        ..DndSchedule::default()
    }
    .view(slack_core::HourClock::TwentyFour);
    assert_eq!(weekdays.days_label, "Weekdays");
    assert!(weekdays.weekend_note && weekdays.days_options[2].checked);
    // Allowed from the end hour (8:00) to the start hour (22:00).
    let hours = weekdays.hours.unwrap();
    assert_eq!(
        (hours.from.label.as_str(), hours.to.label.as_str()),
        ("8:00", "22:00")
    );

    let mut custom = DndSchedule {
        enabled: true,
        days: Days::Custom,
        ..DndSchedule::default()
    };
    custom.week[1].mode = DayMode::AllDay;
    custom.week[2].mode = DayMode::Disabled;
    let v = custom.view(slack_core::HourClock::TwentyFour);
    assert!(v.hours.is_none() && v.custom_days.len() == 7);
    let partial = &v.custom_days[0];
    assert_eq!(
        (partial.name, partial.from_label.as_str()),
        ("Monday", "8:00")
    );
    assert!(partial.to.is_some());
    assert_eq!(partial.from_options.len(), 50);
    assert!(partial.from_options[0].label == "None" && !partial.from_options[0].checked);
    let checked = |r: &DayRowView| {
        r.from_options
            .iter()
            .filter(|c| c.checked)
            .map(|c| c.value)
            .collect::<Vec<_>>()
    };
    assert_eq!(checked(partial), [DayFrom::Time((8, 0))]);
    let none = &v.custom_days[1];
    assert_eq!(none.from_label, "None");
    assert!(none.to.is_none());
    assert_eq!(checked(none), [DayFrom::Mode(DayMode::AllDay)]);
    let all = &v.custom_days[2];
    assert_eq!(all.from_label, "All day");
    assert_eq!(checked(all), [DayFrom::Mode(DayMode::Disabled)]);
}
