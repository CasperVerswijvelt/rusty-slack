use super::*;

const TZ: chrono_tz::Tz = chrono_tz::Europe::Brussels;

/// The words for a reply at 2026-12-14 16:28 in Brussels, read on `today` of that month or later.
fn words(clock: HourClock, today: (i32, u32, u32)) -> String {
    let at = chrono::DateTime::parse_from_rfc3339("2026-12-14T16:28:00+01:00").unwrap();
    let ts = format!("{}.000100", at.timestamp());
    let last = LastReply {
        day: local_time(&ts, TZ).date_naive(),
        time: clock_label(&ts, TZ, clock),
    };
    let (y, m, d) = today;
    last.when(NaiveDate::from_ymd_opt(y, m, d).unwrap())
}

#[test]
fn the_last_reply_is_worded_by_how_long_ago_it_was() {
    let h24 = HourClock::TwentyFour;
    assert_eq!(words(h24, (2026, 12, 14)), "today at 16:28");
    assert_eq!(words(h24, (2026, 12, 15)), "yesterday at 16:28");
    assert_eq!(words(h24, (2026, 12, 16)), "2 days ago");
    assert_eq!(words(h24, (2026, 12, 17)), "3 days ago");
    assert_eq!(words(h24, (2027, 1, 13)), "1 month ago");
    assert_eq!(words(h24, (2027, 6, 14)), "6 months ago");
    assert_eq!(words(h24, (2028, 12, 20)), "2 years ago");
    // A clock that runs ahead.
    assert_eq!(words(h24, (2026, 12, 13)), "today at 16:28");
    let h12 = HourClock::Twelve;
    assert!(words(h12, (2026, 12, 14)).ends_with("4:28 PM"));
    assert!(words(h12, (2026, 12, 15)).starts_with("yesterday at "));
}
