//! "Add people" from a pasted list: who it picks, and that only one lookup runs.

use super::details_support::*;
use slack_core::*;
use slack_store::{Store, UserRecord};
use std::sync::atomic::Ordering;

/// A cache that knows `id` as `name`, which nothing loads by itself.
fn store_with(id: &str, name: &str) -> Store {
    let store = Store::open_in_memory().unwrap();
    store
        .put_users(&[UserRecord {
            id: id.into(),
            name: name.into(),
            ..Default::default()
        }])
        .unwrap();
    store
}

fn ask(r: &Run, text: &str, seq: u64) {
    r.send(Command::AddPeopleMany(AddMany {
        conversation: "C2".into(),
        from: ManyFrom::List(text.into()),
        picked: Vec::new(),
        seq,
    }));
}

async fn answer(r: &Run, seq: u64) -> PeopleMany {
    let done = |v: &ViewState| v.add_people_many.as_ref().is_some_and(|m| m.seq == seq);
    let v = r.until(done).await;
    v.add_people_many.clone().unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_name_only_the_cache_knows_gets_a_pill() {
    let r = start_with(Shared::plain(), store_with("U77", "zora")).await;
    ask(&r, "Zora", 1);
    let found = answer(&r, 1).await;
    let ids: Vec<&str> = found.added.iter().map(|p| p.id.as_str()).collect();
    assert_eq!((ids, found.rest.as_str()), (vec!["U77"], ""));
}

/// The member list was not read whole: it is read before anyone is picked.
#[tokio::test(start_paused = true)]
async fn a_list_checks_every_member() {
    let s = Shared::plain();
    *s.member_pages.lock().unwrap() = vec![vec!["U0".into()], vec!["U77".into()]];
    let r = start_with(s, store_with("U77", "zora")).await;
    ask(&r, "zora", 1);
    let found = answer(&r, 1).await;
    assert!(found.added.is_empty());
    assert_eq!(found.line, "Already in this channel: zora.");
}

#[tokio::test(start_paused = true)]
async fn closing_the_picker_stops_its_lookups() {
    let s = Shared::plain();
    s.hold_lookups.store(true, Ordering::SeqCst);
    let r = start(s).await;
    ask(&r, "a@x.com, b@x.com", 1);
    r.settle().await;
    r.send(Command::AddPeopleSearch {
        conversation: String::new(),
        query: String::new(),
        picked: Vec::new(),
    });
    r.settle().await;
    r.s.release_lookups.notify_waiters();
    r.settle().await;
    assert_eq!(*r.s.lookups.lock().unwrap(), ["a@x.com"]);
}
