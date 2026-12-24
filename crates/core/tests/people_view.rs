//! The People view (T5). A fake source; paused tokio time, no network.

mod details_support;

use details_support::*;
use slack_api::{User, UserGroup};
use slack_core::*;
use slack_store::{Store, UserRecord};
use std::sync::atomic::Ordering;

fn cached(id: &str, name: &str, title: &str) -> UserRecord {
    UserRecord {
        id: id.into(),
        name: id.to_lowercase(),
        real_name: format!("{name} Real"),
        display_name: name.into(),
        title: Some(title.into()).filter(|t: &String| !t.is_empty()),
        ..Default::default()
    }
}

fn server(id: &str, name: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        display_name: Some(name.into()),
        ..Default::default()
    }
}

/// A run whose cache holds Sam, Sara (a bot), Saul (deactivated), Sid and yourself.
async fn open(s: Shared) -> Run {
    let store = Store::open_in_memory().unwrap();
    let mut bot = cached("U21", "Sara", "");
    bot.is_bot = true;
    let mut gone = cached("U22", "Saul", "");
    gone.deleted = true;
    store
        .put_users(&[
            cached("U23", "Sid", ""),
            bot,
            gone,
            cached("U20", "Sam", "Designer"),
            cached(ME, "Sal", ""),
        ])
        .unwrap();
    let r = start_with(s, store).await;
    r.send(Command::OpenView(ViewKind::People));
    r.settle().await;
    r
}

fn view(v: &ViewState) -> (ViewStatus, PeopleView) {
    let data = v.view.as_ref().expect("a view");
    (data.state.clone(), data.people().expect("people").clone())
}

fn ids(r: &Run) -> Vec<String> {
    let (_, p) = view(&r.core.view());
    p.people.into_iter().map(|h| h.person.user).collect()
}

fn find(r: &Run, query: &str) {
    r.send(Command::SetPeopleQuery {
        query: query.into(),
    });
}

fn found(s: Shared, people: Vec<User>) -> Shared {
    *s.found.lock().unwrap() = Some(people);
    s
}

#[tokio::test(start_paused = true)]
async fn without_a_query_known_people_show_by_name_without_bots_and_deactivated() {
    let r = open(Shared::plain()).await;
    let ids = ids(&r);
    for out in ["U21", "U22"] {
        assert!(!ids.iter().any(|i| i == out), "{out} in {ids:?}");
    }
    let at = |id: &str| ids.iter().position(|i| i == id).unwrap();
    assert!(at("U20") < at("U23"));
    let (status, p) = view(&r.core.view());
    assert_eq!(status, ViewStatus::Ready);
    let sam = p.people.iter().find(|h| h.person.user == "U20").unwrap();
    assert_eq!(
        (sam.person.name.as_str(), sam.person.second_name.as_str()),
        ("Sam", "Sam Real")
    );
    assert_eq!(sam.title, "Designer");
    assert!(p.note.contains("Acme"));
    assert!(r.s.people_queries.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn known_matches_show_first_then_slacks_without_duplicates() {
    let mut bot = server("U31", "Sandbot");
    bot.is_bot = true;
    let s = found(
        Shared::plain(),
        vec![server("U30", "Sasha"), server("U20", "Sam"), bot],
    );
    s.hold_people.store(true, Ordering::SeqCst);
    let r = open(s).await;
    find(&r, "sa");
    r.settle().await;
    // Before Slack answered.
    assert_eq!(ids(&r), ["U20"]);
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(r.s.people_queries.lock().unwrap().len(), 1);
    r.s.release_people.notify_one();
    r.until(|v| view(v).1.people.len() == 2).await;
    assert_eq!(ids(&r), ["U20", "U30"]);
    // No person was looked up one by one.
    assert!(
        r.s.user_calls
            .lock()
            .unwrap()
            .iter()
            .all(|u| !u.starts_with("U2"))
    );
}

#[tokio::test(start_paused = true)]
async fn typing_asks_slack_once_it_rests() {
    let r = open(found(Shared::plain(), vec![])).await;
    for q in ["s", "sa", "sas"] {
        find(&r, q);
    }
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(*r.s.people_queries.lock().unwrap(), ["sas|1"]);
}

#[tokio::test(start_paused = true)]
async fn an_older_answer_never_replaces_a_newer_one() {
    let s = found(Shared::plain(), vec![server("U30", "Sasha")]);
    s.hold_people.store(true, Ordering::SeqCst);
    let r = open(s).await;
    find(&r, "sas");
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    r.s.hold_people.store(false, Ordering::SeqCst);
    *r.s.found.lock().unwrap() = Some(vec![server("U32", "Sid Two")]);
    find(&r, "sid");
    r.until(|v| view(v).1.people.len() == 2).await;
    r.s.release_people.notify_one();
    r.settle().await;
    assert_eq!(ids(&r), ["U23", "U32"]);
}

#[tokio::test(start_paused = true)]
async fn a_failing_server_keeps_the_known_matches_and_says_so() {
    let r = open(Shared::plain()).await;
    find(&r, "sam");
    let v = r.until(|v| view(v).1.note.contains("couldn't")).await;
    assert_eq!(view(&v).0, ViewStatus::Ready);
    assert_eq!(ids(&r), ["U20"]);
    // Opening the view again asks again.
    r.send(Command::OpenView(ViewKind::Home));
    r.send(Command::OpenView(ViewKind::People));
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert_eq!(r.s.people_queries.lock().unwrap().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn an_empty_result_loads_until_slack_answered() {
    let s = found(Shared::plain(), vec![]);
    s.hold_people.store(true, Ordering::SeqCst);
    let r = open(s).await;
    find(&r, "zzz");
    r.settle().await;
    assert_eq!(view(&r.core.view()).0, ViewStatus::Loading);
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    r.s.release_people.notify_one();
    let v = r.until(|v| view(v).0 == ViewStatus::Ready).await;
    assert!(view(&v).1.people.is_empty());
    assert!(view(&v).1.empty.contains("zzz"));
}

#[tokio::test(start_paused = true)]
async fn back_and_forward_keep_the_find_text_and_tab() {
    let r = open(found(Shared::plain(), vec![])).await;
    find(&r, "sa");
    r.send(Command::SetPeopleTab(PeopleTab::Groups));
    r.send(Command::OpenView(ViewKind::Threads));
    r.until(|v| v.view.as_ref().is_some_and(|d| d.kind == ViewKind::Threads))
        .await;
    r.send(Command::Back);
    let v = r
        .until(|v| v.view.as_ref().is_some_and(|d| d.kind == ViewKind::People))
        .await;
    assert_eq!(
        (view(&v).1.query.as_str(), view(&v).1.tab),
        ("sa", PeopleTab::Groups)
    );
}

fn group(id: &str, handle: &str, name: &str) -> UserGroup {
    UserGroup {
        id: id.into(),
        handle: handle.into(),
        name: name.into(),
        description: "Does it".into(),
        user_count: 3,
        users: vec![],
    }
}

#[tokio::test(start_paused = true)]
async fn the_groups_tab_lists_and_filters_the_groups() {
    let s = Shared::plain();
    *s.groups.lock().unwrap() = vec![
        group("S2", "ops", "Operations"),
        group("S1", "eng", "Engineering"),
    ];
    let r = open(s).await;
    r.send(Command::SetPeopleTab(PeopleTab::Groups));
    let v = r.until(|v| view(v).1.groups.len() == 2).await;
    let first = &view(&v).1.groups[0];
    assert_eq!(
        (
            first.id.as_str(),
            first.handle.as_str(),
            first.about.as_str()
        ),
        ("S1", "@eng", "3 members \u{b7} Does it")
    );
    find(&r, "@op");
    r.until(|v| view(v).1.groups.iter().map(|g| &g.id).eq(["S2"]))
        .await;
}

#[tokio::test(start_paused = true)]
async fn no_user_groups_and_a_failed_list_differ() {
    let r = open(Shared::plain()).await;
    r.send(Command::SetPeopleTab(PeopleTab::Groups));
    let v = r
        .until(|v| view(v).1.tab == PeopleTab::Groups && view(v).0 == ViewStatus::Ready)
        .await;
    assert_eq!(view(&v).1.empty, "No user groups");

    let s = Shared::plain();
    s.fail_groups.store(true, Ordering::SeqCst);
    let r = open(s).await;
    r.send(Command::SetPeopleTab(PeopleTab::Groups));
    r.until(|v| matches!(view(v).0, ViewStatus::Error(_))).await;
}

#[tokio::test(start_paused = true)]
async fn you_are_listed_and_found_marked_as_yourself() {
    let r = open(found(Shared::plain(), vec![])).await;
    let mine = |r: &Run| {
        let (_, p) = view(&r.core.view());
        let hit = p.people.into_iter().find(|h| h.person.user == ME);
        hit.map(|h| h.person.is_self)
    };
    assert_eq!(mine(&r), Some(true));
    let (_, p) = view(&r.core.view());
    let me = p.people.into_iter().find(|h| h.person.user == ME).unwrap();
    find(&r, &me.person.name);
    r.settle().await;
    assert_eq!(mine(&r), Some(true));
}

#[tokio::test(start_paused = true)]
async fn titles_and_group_texts_are_unescaped() {
    let s = Shared::plain();
    let mut g = group("S1", "rd", "R&amp;D");
    g.description = "a &lt; b".into();
    *s.groups.lock().unwrap() = vec![g];
    let store = Store::open_in_memory().unwrap();
    store
        .put_users(&[cached("U40", "Tess", "Sales &amp; Support")])
        .unwrap();
    let r = start_with(s, store).await;
    r.send(Command::OpenView(ViewKind::People));
    r.settle().await;
    let (_, p) = view(&r.core.view());
    let tess = p.people.iter().find(|h| h.person.user == "U40").unwrap();
    assert_eq!(tess.title, "Sales & Support");
    r.send(Command::SetPeopleTab(PeopleTab::Groups));
    find(&r, "r&d");
    let v = r.until(|v| view(v).1.groups.len() == 1).await;
    let g = &view(&v).1.groups[0];
    assert_eq!(
        (g.name.as_str(), g.about.as_str()),
        ("R&D", "3 members \u{b7} a < b")
    );
}
