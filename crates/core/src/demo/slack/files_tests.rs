use super::*;
use crate::demo::{MAIN, build, fill};
use slack_api::FileTypes;
use slack_api::SearchSort;
use slack_store::Store;
use std::collections::HashSet;

const DESIGN: &str = "CDEMODSN";

fn index() -> Index {
    let store = Store::open_in_memory().unwrap();
    fill(&store, &build()).unwrap();
    Index::build(&store, &MAIN).unwrap()
}

fn query(page: u32) -> FilesQuery {
    FilesQuery {
        page,
        count: 50,
        ..FilesQuery::default()
    }
}

/// Every file of `q`, over all its pages.
fn all(index: &Index, mut q: FilesQuery) -> Vec<FileEntry> {
    let mut out = Vec::new();
    loop {
        let page = list(index, &q);
        out.extend(page.files);
        if q.page >= page.pages {
            assert_eq!(out.len() as u32, page.total);
            return out;
        }
        q.page += 1;
    }
}

#[test]
fn pages_are_newest_first_without_repeats() {
    let index = index();
    let in_design = FilesQuery {
        channel: Some(DESIGN.into()),
        ..query(1)
    };
    let first = list(&index, &in_design);
    assert_eq!((first.page, first.files.len()), (1, 50));
    assert!(first.pages >= 3, "{}", first.pages);
    let files = all(&index, in_design.clone());
    let ids: HashSet<&str> = files.iter().map(|f| f.file.id.as_str()).collect();
    assert_eq!(ids.len(), files.len());
    assert!(files.windows(2).all(|w| w[0].created >= w[1].created));
    assert!(
        files
            .iter()
            .all(|f| f.shares.iter().any(|s| s.channel == DESIGN))
    );
    let past = FilesQuery {
        page: first.pages + 1,
        ..in_design
    };
    assert!(list(&index, &past).files.is_empty());
}

#[test]
fn filters_by_type_and_person() {
    let index = index();
    let every = all(&index, query(1));
    for types in [
        FileTypes::Images,
        FileTypes::Pdfs,
        FileTypes::Snippets,
        FileTypes::Zips,
        FileTypes::Spaces,
        FileTypes::Gdocs,
    ] {
        let q = FilesQuery {
            types: Some(types),
            ..query(1)
        };
        let found = all(&index, q);
        assert!(!found.is_empty(), "{types:?}");
        assert!(found.len() < every.len(), "{types:?}");
        assert!(
            found.iter().all(|f| FileKind::from(types).matches(f)),
            "{types:?}"
        );
    }
    let people: HashSet<&str> = every.iter().filter_map(|f| f.user.as_deref()).collect();
    assert!(people.len() >= 3, "{people:?}");
    let q = FilesQuery {
        user: Some("UDEMO4".into()),
        ..query(1)
    };
    let hers = all(&index, q);
    assert!(!hers.is_empty());
    assert!(hers.iter().all(|f| f.user.as_deref() == Some("UDEMO4")));
}

#[test]
fn shares_point_at_demo_messages_and_info_and_search_give_them() {
    let index = index();
    let every = all(&index, query(1));
    for f in &every {
        for s in &f.shares {
            let (_, messages) = index.convs.iter().find(|c| c.0.id == s.channel).unwrap();
            let m = messages.iter().find(|m| m.ts == s.ts).unwrap();
            assert_eq!(s.thread_ts.is_some(), is_reply(m));
        }
    }
    assert_eq!(
        every
            .iter()
            .filter(|f| f.file.id.starts_with("FDEMOX"))
            .count(),
        EXTRAS.len()
    );
    let threaded = every
        .iter()
        .find(|f| f.shares.iter().any(|s| s.thread_ts.is_some()))
        .unwrap();
    assert_eq!(info(&index, &threaded.file.id).unwrap(), *threaded);
    assert!(info(&index, "FNONE").is_err());

    let found = crate::demo::search::files(
        &index,
        &Default::default(),
        "slow_queries",
        1,
        chrono_tz::UTC,
        SearchSort::Newest,
    );
    assert_eq!(found.files.len(), 1);
    assert!(found.files[0].shares[0].thread_ts.is_some());
}
