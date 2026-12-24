use super::*;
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
    assert_eq!(kept, ["f", "e", "d", "c", "b"]);
    remember(&mut r, ":bus:", "c", ClearAfter::Today, false);
    remember(
        &mut r,
        ":calendar:",
        "In a meeting",
        ClearAfter::Never,
        false,
    );
    assert_eq!(texts(&r)[..2], [("c", "today"), ("f", "1h")]);
    assert_eq!(r.len(), 5);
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
fn dialog_words_ends_and_the_pause_already_on() {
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

    let d = StatusDialog {
        current_end: Some(now + 3600),
        ..d
    };
    assert_eq!(d.clear_label(ClearAfter::At(now + 3600)), "Current end");
    let other = d.clear_label(ClearAfter::At(now + 7200));
    assert!(other.contains(" at "), "{other}");
    assert_eq!(d.clear_label(ClearAfter::Today), "Today");
    assert!(d.custom_end("2020-01-01", (9, 0)).is_err());
    let (date, time) = d.custom_default();
    let end = d.custom_end(&date, time).unwrap();
    assert!(matches!(end, ClearAfter::At(t) if t > now));
}
