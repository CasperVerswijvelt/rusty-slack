use super::*;
use crate::demo::{MAIN, build, fill};

fn demo() -> (Index, Marks) {
    let data = build();
    let store = Store::open_in_memory().unwrap();
    fill(&store, &data).unwrap();
    let marks = Marks {
        pins: pinned(&data),
        ..Marks::default()
    };
    (Index::build(&store, &MAIN).unwrap(), marks)
}

/// Every page of `q` in order `sort`.
fn messages(d: &(Index, Marks), q: &str, sort: SearchSort) -> Vec<SearchMatch> {
    let page = |n| search(&d.0, &d.1, q, n, chrono_tz::UTC, sort);
    (1..=page(1).pages).flat_map(|n| page(n).matches).collect()
}

fn file_ids(d: &(Index, Marks), q: &str, sort: SearchSort) -> Vec<String> {
    let mut ids = Vec::new();
    for n in 1.. {
        let page = files(&d.0, &d.1, q, n, chrono_tz::UTC, sort);
        ids.extend(page.files.into_iter().map(|f| f.file.id));
        if !page.has_more {
            break;
        }
    }
    ids
}

#[test]
fn demo_sorts() {
    let d = demo();
    let newest = messages(&d, "the", SearchSort::Newest);
    let mut oldest = messages(&d, "the", SearchSort::Oldest);
    oldest.reverse();
    assert!(newest.len() > 1);
    assert_eq!(newest, oldest);
    let at: Vec<_> = newest.iter().map(|m| ts_num(&m.ts)).collect();
    assert!(at.windows(2).all(|w| w[0] >= w[1]), "newest first");

    let relevant = messages(&d, "the", SearchSort::Relevant);
    assert_ne!(relevant, newest);
    let ranks: Vec<_> = relevant
        .iter()
        .map(|m| (m.text.matches('\u{E000}').count(), ts_num(&m.ts)))
        .collect();
    assert!(ranks.windows(2).all(|w| w[0] >= w[1]), "hits, then newest");

    let newest = file_ids(&d, "", SearchSort::Newest);
    let mut oldest = file_ids(&d, "", SearchSort::Oldest);
    oldest.reverse();
    assert!(newest.len() > 1);
    assert_eq!(newest, oldest);
    assert_eq!(file_ids(&d, "", SearchSort::Relevant), newest);
}
