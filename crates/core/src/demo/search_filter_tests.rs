//! Demo search answers every filter the chips offer.

use super::*;
use crate::demo::{MAIN, build, fill};
use crate::{DateChoice, FilterEdit, HasKind, set_filter};
use chrono::NaiveDate;

#[test]
fn demo_answers_every_chip_filter() {
    let data = build();
    let store = Store::open_in_memory().unwrap();
    fill(&store, &data).unwrap();
    let index = Index::build(&store, &MAIN).unwrap();
    let first = index
        .convs
        .iter()
        .find_map(|(c, all)| Some((c.id.clone(), all.first()?.ts.clone())))
        .unwrap();
    let marks = Marks {
        pins: pinned(&data),
        saved: [first].into(),
    };
    // The demo's own day.
    let today = NaiveDate::from_ymd_opt(2026, 12, 14).unwrap();
    let has = [
        HasKind::Link,
        HasKind::File,
        HasKind::Reaction,
        HasKind::Pin,
        HasKind::Thread,
        HasKind::Saved,
    ]
    .map(|k| FilterEdit::SetHas(k, true));
    let dates = [
        DateChoice::Today,
        DateChoice::Yesterday,
        DateChoice::LastDays(7),
        DateChoice::LastDays(30),
        DateChoice::LastDays(90),
        DateChoice::On(today),
        DateChoice::Before(today),
        DateChoice::After(today.pred_opt().unwrap()),
    ]
    .map(FilterEdit::Date);
    for edit in has.into_iter().chain(dates) {
        let query = set_filter("", edit, today);
        assert!(
            !matching(&index, &marks, &query, chrono_tz::UTC).is_empty(),
            "{query}"
        );
    }
}
