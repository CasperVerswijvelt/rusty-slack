//! Where the page and day keys of a focused message go.

use super::*;

/// Rows of messages at these times (unix seconds), with their day lines as seen in `tz`.
fn rows(times: &[i64], tz: chrono_tz::Tz) -> Vec<MessageRow> {
    let msgs: Vec<MessageRecord> = times.iter().map(|&t| msg(t, None, "")).collect();
    message_rows(&msgs, &Names, tz, RowContext::default())
}

/// 2026-12-01 00:00 UTC.
const DAY: i64 = 1_796_083_200;
const HOUR: i64 = 3600;

fn day(rows: &[MessageRow], at: usize, forward: bool) -> usize {
    let to = day_neighbour(rows, &rows[at].ts, forward).expect("a message");
    rows.iter().position(|r| r.ts == to).unwrap()
}

#[test]
fn a_day_step_goes_to_the_first_message_of_the_next_day_with_messages() {
    let times = [
        DAY + 9 * HOUR,
        DAY + 10 * HOUR,
        DAY + 24 * HOUR + 9 * HOUR,
        DAY + 24 * HOUR + 10 * HOUR,
        // A day without messages lies between.
        DAY + 72 * HOUR + 9 * HOUR,
        DAY + 72 * HOUR + 10 * HOUR,
    ];
    let rows = rows(&times, chrono_tz::Tz::UTC);
    for (at, previous, next) in [(0, 0, 2), (1, 0, 2), (2, 0, 4), (3, 0, 4), (5, 2, 5)] {
        assert_eq!(day(&rows, at, false), previous, "before {at}");
        assert_eq!(day(&rows, at, true), next, "after {at}");
    }
    assert_eq!(day_neighbour(&rows, "1.000000", true), None);
}

#[test]
fn a_day_ends_at_midnight_in_the_users_zone() {
    // 22:00, 23:30 and 01:00 UTC: the first two are a day apart in Brussels (UTC+1).
    let times = [DAY + 22 * HOUR, DAY + 23 * HOUR + 1800, DAY + 25 * HOUR];
    let utc = rows(&times, chrono_tz::Tz::UTC);
    assert_eq!(day(&utc, 0, true), 2);
    let brussels = rows(&times, chrono_tz::Europe::Brussels);
    assert_eq!(day(&brussels, 0, true), 1);
    assert_eq!(day(&brussels, 2, false), 0);
}

#[test]
fn a_page_step_moves_by_one_less_than_the_messages_in_sight() {
    let times: Vec<i64> = (0..10).map(|i| DAY + i * 60).collect();
    let rows = rows(&times, chrono_tz::Tz::UTC);
    let page = |at: usize, in_sight, forward| {
        let to = page_neighbour(&rows, &rows[at].ts, in_sight, forward).unwrap();
        rows.iter().position(|r| r.ts == to).unwrap()
    };
    assert_eq!(page(9, 5, false), 5);
    assert_eq!(page(2, 5, false), 0);
    assert_eq!(page(2, 5, true), 6);
    assert_eq!(page(8, 5, true), 9);
    // One message fills the view, or none is known: still a step.
    assert_eq!(page(5, 1, false), 4);
    assert_eq!(page(5, 0, true), 6);
    assert_eq!(page_neighbour(&rows, "1.000000", 5, true), None);
}
