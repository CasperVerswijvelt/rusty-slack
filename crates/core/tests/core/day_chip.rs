use super::*;
use chrono::NaiveDate;

fn d(y: i32, m: u32, day: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, day).unwrap()
}

#[test]
fn label_names_today_and_yesterday() {
    let today = d(2026, 12, 22);
    assert_eq!(day_chip_label(today, today), "Today");
    assert_eq!(day_chip_label(d(2026, 12, 21), today), "Yesterday");
}

#[test]
fn label_is_weekday_day_month_in_the_current_year() {
    let today = d(2026, 12, 22);
    assert_eq!(
        day_chip_label(d(2026, 12, 17), today),
        "Thursday, 17 December"
    );
    assert_eq!(day_chip_label(d(2026, 1, 1), today), "Thursday, 1 January");
}

#[test]
fn label_adds_the_year_only_for_another_year() {
    let today = d(2026, 12, 22);
    assert_eq!(
        day_chip_label(d(2025, 12, 22), today),
        "Monday, 22 December 2025"
    );
    // A day after today (a clock that runs behind) is an ordinary date.
    assert_eq!(
        day_chip_label(d(2026, 12, 23), today),
        "Wednesday, 23 December"
    );
}

#[test]
fn label_yesterday_crosses_month_and_year_boundaries() {
    assert_eq!(day_chip_label(d(2026, 12, 31), d(2027, 1, 1)), "Yesterday");
    assert_eq!(day_chip_label(d(2026, 2, 28), d(2026, 3, 1)), "Yesterday");
    assert_eq!(day_chip_label(d(2024, 2, 29), d(2024, 3, 1)), "Yesterday");
    // Two days back over New Year is the old year, with its year.
    assert_eq!(
        day_chip_label(d(2026, 12, 30), d(2027, 1, 1)),
        "Wednesday, 30 December 2026"
    );
    // The last day of the year, seen on 31 December, is not the new year's.
    assert_eq!(day_chip_label(d(2026, 12, 31), d(2026, 12, 31)), "Today");
}

#[test]
fn today_follows_the_local_zone() {
    // 23:30 UTC on 21 December is already 22 December in Brussels, and still 21st in UTC.
    let at = Utc.with_ymd_and_hms(2026, 12, 21, 23, 30, 0).unwrap();
    assert_eq!(day_in(at, chrono_tz::Europe::Brussels), d(2026, 12, 22));
    assert_eq!(day_in(at, chrono_tz::Tz::UTC), d(2026, 12, 21));
}

fn items_of(msgs: &[MessageRecord]) -> Vec<ListItem> {
    let rows = rows_for(msgs, None);
    list_items(&rows)
}

#[test]
fn a_day_item_opens_each_day_and_every_message_follows_its_own() {
    let msgs = [
        msg(utc(2026, 12, 20, 10, 0), Some("U1"), "a"),
        msg(utc(2026, 12, 20, 11, 0), Some("U1"), "b"),
        msg(utc(2026, 12, 21, 10, 0), Some("U1"), "c"),
        msg(utc(2026, 12, 22, 10, 0), Some("U1"), "d"),
        msg(utc(2026, 12, 22, 11, 0), Some("U1"), "e"),
    ];
    let items = items_of(&msgs);
    let day = |y, m, n| d(y, m, n);
    assert_eq!(
        items,
        [
            ListItem::Day {
                day: day(2026, 12, 20),
                row: 0
            },
            ListItem::Message(0),
            ListItem::Message(1),
            ListItem::Day {
                day: day(2026, 12, 21),
                row: 2
            },
            ListItem::Message(2),
            ListItem::Day {
                day: day(2026, 12, 22),
                row: 3
            },
            ListItem::Message(3),
            ListItem::Message(4),
        ]
    );
    // Rune marks these as the sticky headers.
    assert_eq!(header_items(&items), [0, 3, 5]);
}

#[test]
fn an_empty_list_has_no_items_and_one_day_has_one_header() {
    assert!(items_of(&[]).is_empty());
    let one = items_of(&[msg(utc(2026, 12, 22, 10, 0), Some("U1"), "a")]);
    assert_eq!(header_items(&one), [0]);
    assert_eq!(one.len(), 2);
}

#[test]
fn the_new_line_rides_on_the_message_below_its_day() {
    // The first unread message starts a day: the day item comes first, the New line stays on
    // the message row, so the two never swap.
    let msgs = [
        msg(utc(2026, 12, 21, 10, 0), Some("U2"), "a"),
        msg(utc(2026, 12, 22, 10, 0), Some("U2"), "b"),
    ];
    let rows = rows_for(&msgs, Some(&msgs[0].ts));
    let items = list_items(&rows);
    assert_eq!(
        items[2],
        ListItem::Day {
            day: d(2026, 12, 22),
            row: 1
        }
    );
    assert_eq!(items[3], ListItem::Message(1));
    assert!(rows[1].new_divider);
}

#[test]
fn older_history_above_moves_the_first_day_header_down() {
    let later = [
        msg(utc(2026, 12, 22, 10, 0), Some("U1"), "c"),
        msg(utc(2026, 12, 22, 11, 0), Some("U1"), "d"),
    ];
    let mut all = vec![msg(utc(2026, 12, 21, 9, 0), Some("U1"), "a")];
    all.extend(later.iter().cloned());
    assert_eq!(header_items(&items_of(&later)), [0]);
    assert_eq!(header_items(&items_of(&all)), [0, 2]);
    // An older page of the same day leaves a single header at the top.
    let mut same_day = vec![msg(utc(2026, 12, 22, 8, 0), Some("U1"), "z")];
    same_day.extend(later.iter().cloned());
    assert_eq!(header_items(&items_of(&same_day)), [0]);
}
