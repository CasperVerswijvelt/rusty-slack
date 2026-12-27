//! Who a name in the query means, and what the pickers list and check for it.

use super::*;
use crate::FilterKind;
use crate::search_filters::answer_people;
use slack_store::{ConversationKind, ConversationRecord};

fn person(id: &str, handle: &str, shown: &str, real: &str) -> UserRecord {
    UserRecord {
        id: id.into(),
        name: handle.into(),
        display_name: shown.into(),
        real_name: real.into(),
        ..UserRecord::default()
    }
}

/// You are U0; a DM `D<n>` with `U<n>` for each of `dms`; `loaded` users are in the model and
/// `cached` ones only in the cache.
fn model(dms: &[u32], loaded: &[UserRecord], cached: &[UserRecord]) -> Model {
    let mut m = Model {
        self_id: Some("U0".into()),
        convs: dms
            .iter()
            .map(|n| ConversationRecord {
                id: format!("D{n}"),
                name: String::new(),
                kind: ConversationKind::Im,
                is_private: true,
                unread: false,
                mentions: 0,
                latest_ts: None,
                dm_peer: Some(format!("U{n}")),
                mpim_members: Vec::new(),
                last_read: None,
            })
            .collect(),
        ..Model::default()
    };
    for u in loaded {
        m.users.insert(u.id.clone(), u.clone());
    }
    m.set_known(0, cached.to_vec());
    m
}

fn sent(load: Option<Load>) -> String {
    match load {
        Some(Load::Fetch { query, .. }) => query,
        _ => panic!("nothing fetched"),
    }
}

/// The people and the checked DM rows after the pickers asked for `text`.
fn picked(m: &mut Model, text: &str) -> (PeopleOptions, Vec<String>) {
    answer_people(m, text.into());
    let v = m.view(chrono_tz::UTC);
    let found = v.search.as_ref().and_then(|s| s.people_options.clone());
    let checked = v.place_options("").into_iter().filter(|o| o.checked);
    (found.expect("answered"), checked.map(|o| o.id).collect())
}

/// What picking the DM row `id` writes into `query`.
fn pick_dm(m: &mut Model, query: &str, id: &str) -> String {
    let v = m.view(chrono_tz::UTC);
    let row = v.place_options("").into_iter().find(|o| o.id == id);
    crate::set_filter(query, row.expect("row").edit, chrono::NaiveDate::default())
}

#[test]
fn a_name_keeps_the_person_it_first_meant() {
    let sam = person("U9", "sam.n", "Sam", "Sam Nine");
    let other = person("U3", "sam.t", "Sam", "Sam Three");
    let mut m = model(
        &[9],
        std::slice::from_ref(&sam),
        &[sam.clone(), other.clone()],
    );
    let q = "x in:@Sam";
    assert_eq!(sent(begin(&mut m, q, SearchTab::Messages, 1)), "in:<@U9> x");
    // The lower id is loaded later.
    m.users.insert(other.id.clone(), other);
    assert_eq!(
        sent(refine::begin(&mut m, q, SearchSort::Newest)),
        "in:<@U9> x"
    );
    let state = &mut m.search.as_mut().unwrap().messages.state;
    state.status = SearchStatus::Done;
    state.has_more = true;
    state.page = 1;
    assert_eq!(sent(begin(&mut m, q, SearchTab::Messages, 2)), "in:<@U9> x");
    // Carried to the next chip change, and the checked row is the same person.
    let q = "x in:@Sam has:link";
    assert_eq!(
        sent(refine::begin(&mut m, q, SearchSort::Newest)),
        "in:<@U9> has:link x"
    );
    assert_eq!(picked(&mut m, "").1, ["D9"]);
}

#[test]
fn both_pickers_write_the_id_of_a_shared_name() {
    let sam = person("U9", "sam.n", "Sam", "Sam Nine");
    let cached = [sam.clone(), person("U3", "sam.t", "Sam", "Sam Three")];
    let mut m = model(&[9], std::slice::from_ref(&sam), &cached);
    begin(&mut m, "x", SearchTab::Messages, 1);
    let (found, _) = picked(&mut m, "sam");
    let tokens: Vec<_> = found
        .options
        .iter()
        .map(|o| crate::set_filter("x", o.edit.clone(), chrono::NaiveDate::default()))
        .collect();
    assert_eq!(tokens, ["x from:@U3", "x from:@U9"]);
    assert_eq!(pick_dm(&mut m, "x", "D9"), "x in:@U9");
}

#[test]
fn a_dm_row_is_checked_by_id_alias_or_the_name_that_means_it() {
    let nine = person("U9", "sam.n", "Sam", "Sam Nine");
    let three = person("U3", "sam.t", "Sam", "Sam Three");
    for (query, want) in [
        // A shared name means one of them alone: the lower id.
        ("x in:@Sam", vec!["D3"]),
        ("x in:@U9", vec!["D9"]),
        ("x in:@\"sam nine\"", vec!["D9"]),
        ("x in:@sam.n", vec!["D9"]),
        ("x in:sam.n", vec![]),
        ("x -in:@sam.n", vec![]),
    ] {
        let mut m = model(&[9, 3], &[nine.clone(), three.clone()], &[]);
        begin(&mut m, query, SearchTab::Messages, 1);
        assert_eq!(picked(&mut m, "").1, want, "{query}");
    }
}

#[test]
fn a_dm_negation_of_the_picked_person_goes() {
    let ana = person("U1", "ana", "Ana", "Ana Real");
    let mut m = model(&[1], &[ana], &[]);
    begin(&mut m, "x", SearchTab::Messages, 1);
    picked(&mut m, "");
    assert_eq!(
        pick_dm(&mut m, "x -in:@\"Ana Real\" -in:#ops", "D1"),
        "x -in:#ops in:@Ana"
    );
}

#[test]
fn recent_people_come_first_without_bots_or_deleted() {
    let users = [
        person("U1", "ana", "Ana", ""),
        person("U2", "bot", "Bot", ""),
        person("U3", "cas", "Cas", ""),
        person("U4", "gone", "Gone", ""),
        person("U5", "eve", "Eve", ""),
    ];
    let mut users = users.to_vec();
    users[1].is_bot = true;
    users[3].deleted = true;
    let mut m = model(&[1, 2, 3, 4, 5], &users, &[]);
    m.recents = ["D5", "D2", "D4", "D3"].map(String::from).to_vec();
    begin(&mut m, "x", SearchTab::Messages, 1);
    let (found, _) = picked(&mut m, "");
    let ids: Vec<_> = found.options.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["U5", "U3", "U1"]);
}

#[test]
fn listing_people_loads_nobody_and_picks_the_letter_for_the_tile() {
    let zoe = person("U7", "zoe", "(Zoe)", "");
    let mut m = model(&[], &[], &[zoe]);
    begin(&mut m, "x", SearchTab::Messages, 1);
    let before = m.users.generation;
    let (found, _) = picked(&mut m, "zo");
    assert_eq!(found.options[0].tile, "Z");
    assert_eq!(m.users.generation, before);
    assert!(!m.users.contains_key("U7"));
    // The search that names them loads them.
    let q = crate::set_filter(
        "x",
        found.options[0].edit.clone(),
        chrono::NaiveDate::default(),
    );
    assert_eq!(
        sent(refine::begin(&mut m, &q, SearchSort::Relevant)),
        "from:<@U7> x"
    );
    assert!(m.users.contains_key("U7"));
    let chips = m.view(chrono_tz::UTC).search.expect("open").chips;
    let from = chips.iter().find(|c| c.kind == FilterKind::From);
    assert_eq!(from.and_then(|c| c.value.as_deref()), Some("(Zoe)"));
}

#[test]
fn me_is_you_unless_someone_is_named_me() {
    let you = person("U0", "cas", "Cas", "");
    let m = model(&[], std::slice::from_ref(&you), &[]);
    for (typed, want) in [
        ("from:me", "from:<@U0>"),
        ("from:@ME", "from:<@U0>"),
        ("-from:Me", "-from:<@U0>"),
        ("in:me", "in:<@U0>"),
        ("in:@me", "in:<@U0>"),
        ("in:#me", "in:#me"),
    ] {
        assert_eq!(api_query(&m, typed), want, "{typed}");
    }
    let named = person("U5", "me", "Me", "");
    for (loaded, cached) in [
        (vec![you.clone(), named.clone()], vec![]),
        (vec![you.clone()], vec![named]),
    ] {
        let m = model(&[], &loaded, &cached);
        assert_eq!(api_query(&m, "from:me"), "from:<@U5>");
    }
}

/// A loaded tab with another page to ask for.
fn more(m: &mut Model) {
    let state = &mut m.search.as_mut().unwrap().messages.state;
    state.status = SearchStatus::Done;
    state.has_more = true;
    state.page = 1;
}

#[test]
fn an_unresolved_name_stays_unresolved_until_a_refine() {
    let mut m = model(&[9, 3], &[], &[]);
    let q = "x from:@Sam";
    let first = sent(begin(&mut m, q, SearchTab::Messages, 1));
    assert_eq!(first, "from:@Sam x");
    more(&mut m);
    for u in [
        person("U9", "sam.n", "Sam", "Sam Nine"),
        person("U3", "sam.t", "Sam", "Sam Three"),
    ] {
        m.users.insert(u.id.clone(), u);
    }
    assert_eq!(sent(begin(&mut m, q, SearchTab::Messages, 2)), first);
    assert_eq!(sent(press(&mut m, SearchTab::Files)), first);
    // Pressed again before the page showed it: nothing starts over.
    assert!(press(&mut m, SearchTab::Files).is_none());
    let chips = m.view(chrono_tz::UTC).search.expect("open").chips;
    let from = chips.iter().find(|c| c.kind == FilterKind::From);
    assert_eq!(from.and_then(|c| c.value.as_deref()), Some("Sam"));
    let (found, _) = picked(&mut m, "");
    assert!(found.options.iter().all(|o| !o.checked));
    assert_eq!(
        sent(refine::begin(&mut m, q, SearchSort::Newest)),
        "from:<@U3> x"
    );
}

#[test]
fn a_submitted_query_starts_with_no_pins() {
    let sam = person("U9", "sam.n", "Sam", "Sam Nine");
    let mut m = model(&[], &[sam], &[]);
    begin(&mut m, "x from:@Sam", SearchTab::Messages, 1);
    let other = person("U3", "sam.t", "Sam", "Sam Three");
    m.users.insert(other.id.clone(), other);
    for q in ["y from:@Sam", "x from:@Sam"] {
        let got = sent(begin(&mut m, q, SearchTab::Messages, 1));
        assert!(got.starts_with("from:<@U3> "), "{q}: {got}");
    }
}

#[test]
fn the_completion_of_a_shared_name_outlives_a_pin() {
    let sam = person("U9", "sam.n", "Sam", "Sam Nine");
    let mut m = model(&[], &[sam], &[]);
    let q = "x from:@Sam";
    assert_eq!(
        sent(begin(&mut m, q, SearchTab::Messages, 1)),
        "from:<@U9> x"
    );
    let other = person("U3", "sam.t", "Sam", "Sam Three");
    m.users.insert(other.id.clone(), other);
    let form = m.display.names;
    let write = |id| m.users.search_name(id, form).expect("loaded");
    assert_eq!(write("U9"), "U9");
    // The draft holds what the completion writes for U3, then a chip changes it.
    let draft = format!("x from:@{} has:link", write("U3"));
    assert_eq!(
        sent(refine::begin(&mut m, &draft, SearchSort::Relevant)),
        "from:<@U3> has:link x"
    );
}

#[test]
fn a_cached_person_shares_a_name_too() {
    let sam = person("U9", "sam.n", "Sam", "Sam Nine");
    let cached = [sam.clone(), person("U3", "sam.t", "Sam", "Sam Three")];
    let m = model(&[], std::slice::from_ref(&sam), &cached);
    assert_eq!(
        m.users.search_name("U9", m.display.names).as_deref(),
        Some("U9")
    );
}

#[test]
fn a_resubmit_after_a_failure_keeps_the_other_tabs_people() {
    let sam = person("U9", "sam.n", "Sam", "Sam Nine");
    let mut m = model(&[], &[sam], &[]);
    let q = "x from:@Sam";
    let first = sent(begin(&mut m, q, SearchTab::Files, 1));
    let files = &mut m.search.as_mut().unwrap().files.state;
    files.status = SearchStatus::Done;
    files.has_more = true;
    files.page = 1;
    begin(&mut m, q, SearchTab::Messages, 1);
    let messages = &mut m.search.as_mut().unwrap().messages.state;
    messages.status = SearchStatus::Error("no".into());
    let other = person("U3", "sam.t", "Sam", "Sam Three");
    m.users.insert(other.id.clone(), other);
    begin(&mut m, q, SearchTab::Messages, 1);
    begin(&mut m, q, SearchTab::Files, 1);
    assert_eq!(sent(begin(&mut m, q, SearchTab::Files, 2)), first);
}

#[test]
fn a_retry_looks_again_for_a_name_that_matched_nobody() {
    let q = "x from:@Sam";
    let sam = person("U3", "sam.t", "Sam", "Sam Three");
    // Alone, the failed tab forgets it; with a tab loaded on it, it stays.
    for (files_loaded, want) in [(false, "from:<@U3> x"), (true, "from:@Sam x")] {
        let mut m = model(&[], &[], &[]);
        if files_loaded {
            begin(&mut m, q, SearchTab::Files, 1);
            let files = &mut m.search.as_mut().unwrap().files.state;
            files.status = SearchStatus::Done;
            files.page = 1;
        }
        begin(&mut m, q, SearchTab::Messages, 1);
        let messages = &mut m.search.as_mut().unwrap().messages.state;
        messages.status = SearchStatus::Error("no".into());
        m.users.insert(sam.id.clone(), sam.clone());
        let got = sent(begin(&mut m, q, SearchTab::Messages, 1));
        assert_eq!(got, want, "files loaded: {files_loaded}");
    }
}

#[test]
fn the_same_query_sent_again_keeps_the_people_it_meant() {
    let sam = person("U9", "sam.n", "Sam", "Sam Nine");
    let mut m = model(&[], &[sam], &[]);
    let q = "x from:@Sam in:@Kim";
    begin(&mut m, q, SearchTab::Messages, 1);
    more(&mut m);
    for u in [
        person("U3", "sam.t", "Sam", "Sam Three"),
        person("U4", "kim", "Kim", ""),
    ] {
        m.users.insert(u.id.clone(), u);
    }
    // Who matched nobody is looked for again.
    assert_eq!(
        sent(begin(&mut m, q, SearchTab::Messages, 1)),
        "from:<@U9> in:<@U4> x"
    );
}

#[test]
fn the_same_query_sent_again_drops_a_name_its_person_lost() {
    let sam = person("U9", "sam.n", "Sam", "Sam Nine");
    let mut m = model(&[], &[sam], &[]);
    let q = "x from:@Sam";
    begin(&mut m, q, SearchTab::Messages, 1);
    more(&mut m);
    for u in [
        person("U9", "sam.n", "Bob", "Bob Nine"),
        person("U3", "sam.t", "Sam", "Sam Three"),
    ] {
        m.users.insert(u.id.clone(), u);
    }
    assert_eq!(
        sent(begin(&mut m, q, SearchTab::Messages, 1)),
        "from:<@U3> x"
    );
}

#[test]
fn a_change_or_retry_drops_a_name_only_when_its_person_lost_it() {
    let q = "x from:@Sam";
    for renamed in [false, true] {
        for how in ["chip", "sort", "retry"] {
            let sam = person("U9", "sam.n", "Sam", "Sam Nine");
            let mut m = model(&[], std::slice::from_ref(&sam), &[]);
            begin(&mut m, q, SearchTab::Messages, 1);
            more(&mut m);
            let other = person("U3", "sam.t", "Sam", "Sam Three");
            m.users.insert(other.id.clone(), other);
            if renamed {
                let bob = person("U9", "sam.n", "Bob", "Bob Nine");
                m.users.insert(bob.id.clone(), bob);
            }
            let load = match how {
                "chip" => {
                    let changed = format!("{q} has:link");
                    refine::begin(&mut m, &changed, SearchSort::Relevant)
                }
                "sort" => refine::begin(&mut m, q, SearchSort::Newest),
                _ => {
                    let messages = &mut m.search.as_mut().unwrap().messages.state;
                    messages.status = SearchStatus::Error("no".into());
                    begin(&mut m, q, SearchTab::Messages, 1)
                }
            };
            let got = sent(load);
            let id = if renamed { "U3" } else { "U9" };
            let want = format!("from:<@{id}> ");
            assert!(got.starts_with(&want), "{how} renamed={renamed}: {got}");
        }
    }
}

#[test]
fn a_retry_beside_a_loaded_tab_drops_a_renamed_person() {
    let q = "x from:@Sam";
    let sam = person("U9", "sam.n", "Sam", "Sam Nine");
    let mut m = model(&[], std::slice::from_ref(&sam), &[]);
    begin(&mut m, q, SearchTab::Files, 1);
    let files = &mut m.search.as_mut().unwrap().files.state;
    files.status = SearchStatus::Done;
    files.has_more = true;
    files.page = 1;
    begin(&mut m, q, SearchTab::Messages, 1);
    let messages = &mut m.search.as_mut().unwrap().messages.state;
    messages.status = SearchStatus::Error("no".into());
    let other = person("U3", "sam.t", "Sam", "Sam Three");
    m.users.insert(other.id.clone(), other);
    m.users
        .insert(sam.id.clone(), person("U9", "sam.n", "Bob", "Bob Nine"));
    assert_eq!(
        sent(begin(&mut m, q, SearchTab::Messages, 1)),
        "from:<@U3> x"
    );
    // The files were asked with the old one: they start over.
    let files = &m.search.as_ref().unwrap().files;
    assert_eq!(files.state.status, SearchStatus::Idle);
}

#[test]
fn a_tab_not_loaded_yet_asks_with_the_new_name() {
    let q = "x from:@Sam";
    for renamed in [false, true] {
        let sam = person("U9", "sam.n", "Sam", "Sam Nine");
        let mut m = model(&[], std::slice::from_ref(&sam), &[]);
        begin(&mut m, q, SearchTab::Messages, 1);
        let messages = &mut m.search.as_mut().unwrap().messages.state;
        messages.status = SearchStatus::Done;
        messages.page = 1;
        let other = person("U3", "sam.t", "Sam", "Sam Three");
        m.users.insert(other.id.clone(), other);
        if renamed {
            let bob = person("U9", "sam.n", "Bob", "Bob Nine");
            m.users.insert(bob.id.clone(), bob);
        }
        let got = sent(begin(&mut m, q, SearchTab::Files, 1));
        let id = if renamed { "U3" } else { "U9" };
        assert!(
            got.starts_with(&format!("from:<@{id}> ")),
            "{renamed}: {got}"
        );
        // What was asked with the lost name starts over.
        let messages = &m.search.as_ref().unwrap().messages.state;
        assert_eq!(messages.status == SearchStatus::Idle, renamed);
    }
}

/// The cached list is read now and then; the loaded record is the newer one.
#[test]
fn a_cached_name_its_person_lost_means_them_no_more() {
    let sam = person("U9", "sam.n", "Sam", "Sam Nine");
    let cached = std::slice::from_ref(&sam);
    let mut m = model(&[], cached, cached);
    let q = "x from:@Sam";
    begin(&mut m, q, SearchTab::Messages, 1);
    m.users
        .insert(sam.id.clone(), person("U9", "sam.n", "Bob", "Bob Nine"));
    let messages = &mut m.search.as_mut().unwrap().messages.state;
    messages.status = SearchStatus::Error("no".into());
    assert_eq!(sent(press(&mut m, SearchTab::Messages)), "from:@Sam x");
}

/// Names given, taken over and dropped one user at a time are found as if all users were new.
#[test]
fn a_changed_name_is_found_as_from_scratch() {
    let names = ["sam", "Sam", "kim", ""];
    let mut m = model(&[], &[], &[]);
    let form = m.display.names;
    // Each step gives one of three users another mix of the names, over all the mixes.
    for step in 0..200usize {
        let name = |i: usize| names[(step * 7 / i + step) % 4];
        let id = format!("U{}", step % 3);
        m.users
            .insert(id.clone(), person(&id, name(1), name(3), name(5)));
        let mut fresh = Model::default();
        for u in m.users.values() {
            fresh.users.insert(u.id.clone(), u.clone());
        }
        for n in ["sam", "SAM", "kim", ""] {
            let found = |m: &Model| m.users.find_by_name(n);
            assert_eq!(found(&m), found(&fresh), "step {step}, {n:?}");
        }
        for id in ["U0", "U1", "U2"] {
            let write = |m: &Model| m.users.search_name(id, form);
            assert_eq!(write(&m), write(&fresh), "step {step}, {id}");
        }
    }
}
