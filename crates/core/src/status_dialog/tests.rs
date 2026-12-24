use super::*;
use crate::display::HourClock;
use crate::status::chip;
use slack_store::UserRecord;

fn texts(recents: &[StatusRecentRecord]) -> Vec<(&str, &str)> {
    recents
        .iter()
        .map(|r| (r.text.as_str(), r.clear.as_str()))
        .collect()
}

#[test]
fn recents_are_newest_first_without_doubles_or_defaults() {
    let mut r = Vec::new();
    for text in ["a", "b", "c", "d", "e", "f"] {
        remember(&mut r, ":bus:", text, ClearAfter::Hour1, false);
    }
    let kept: Vec<_> = r.iter().map(|r| r.text.as_str()).collect();
    assert_eq!(kept, ["f", "e", "d"]);
    remember(&mut r, ":bus:", "c", ClearAfter::Today, false);
    remember(&mut r, ":bus:", "e", ClearAfter::Hour1, false);
    remember(&mut r, ":bus:", "c", ClearAfter::Today, false);
    remember(
        &mut r,
        ":calendar:",
        "In a meeting",
        ClearAfter::Never,
        false,
    );
    assert_eq!(texts(&r)[..2], [("c", "today"), ("e", "1h")]);
    assert_eq!(r.len(), 3);
    // Another emoji is another status.
    remember(&mut r, ":car:", "In a meeting", ClearAfter::Never, false);
    assert_eq!(texts(&r)[..2], [("In a meeting", "never"), ("c", "today")]);
}

#[test]
fn a_recent_keeps_its_clear_after_only_when_the_end_was_kept() {
    let mut r = Vec::new();
    remember(&mut r, ":bus:", "a", ClearAfter::At(9), true);
    assert_eq!(texts(&r), [("a", "never")]);
    remember(&mut r, ":bus:", "a", ClearAfter::Hours4, false);
    remember(&mut r, ":bus:", "a", ClearAfter::At(9), true);
    assert_eq!(texts(&r), [("a", "4h")]);
    remember(&mut r, ":bus:", "a", ClearAfter::At(9), false);
    assert_eq!(texts(&r), [("a", "never")]);
    for c in ClearAfter::ALL {
        assert_eq!(ClearAfter::from_key(c.key()), c);
    }
}

#[test]
fn chip_labels() {
    // Saturday 19 Dec 2026, 12:00 UTC.
    let now = 1_797_681_600;
    let label = |text: &str, end: i64, clock| {
        let u = UserRecord {
            status_text: Some(text.into()),
            status_emoji: Some(":bus:".into()),
            status_expiration: Some(end),
            tz: Some("Pacific/Auckland".into()),
            ..Default::default()
        };
        chip(&u, now, chrono_tz::Europe::Brussels, clock, |_| None).map(|c| c.label)
    };
    let (h24, h12) = (HourClock::TwentyFour, HourClock::Twelve);
    let some = |s: &str| Some(s.to_string());
    assert_eq!(
        label("Bus", now + 5400, h24),
        some("Bus \u{b7} Until 14:30")
    );
    assert_eq!(
        label("Bus", now + 5400, h12),
        some("Bus \u{b7} Until 2:30 PM")
    );
    assert_eq!(
        label("Bus", now + 2 * 86_400, h24),
        some("Bus \u{b7} Until Monday")
    );
    assert_eq!(label("Bus", 0, h24), some("Bus"));
    assert_eq!(label("", now + 5400, h24), some("Until 14:30"));
    assert_eq!(label("", 0, h24), some(":bus:"));
    assert_eq!(label("Bus", now, h24), None);
}

#[test]
fn a_longer_pause_that_is_not_ours_is_a_hint() {
    let now = now_secs();
    let mut m = Model::default();
    m.dnd.snooze_until = Some(now + 7200);
    m.dnd.known = true;
    let d = m.status_dialog(Tz::UTC);
    assert!(d.pause_hint(ClearAfter::Hour1).is_some());
    assert_eq!(d.pause_hint(ClearAfter::Hours4), None);
    assert_eq!(d.pause_hint(ClearAfter::Never), None);
    m.status_kept.pause = Some(now + 7200);
    let ours = m.status_dialog(Tz::UTC);
    assert_eq!(ours.pause_hint(ClearAfter::Hour1), None);
}

#[test]
fn a_chosen_end_is_ahead_and_within_a_year() {
    let now = now_secs();
    let d = Model::default().status_dialog(Tz::UTC);
    assert!(d.custom_end("2020-01-01", (9, 0)).is_err());
    let day = |d: NaiveDate| d.format("%Y-%m-%d").to_string();
    assert!(d.custom_end(&day(d.last_day()), (0, 0)).is_ok());
    let after = d.last_day().succ_opt().unwrap();
    assert!(d.custom_end(&day(after), (0, 0)).is_err());
    let (date, time) = d.custom_default();
    let end = d.custom_end(&date, time).unwrap();
    assert!(matches!(end, ClearAfter::At(t) if t > now));
}
