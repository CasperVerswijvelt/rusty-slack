//! The filters against the running core: what the pickers write and send, and the Channels
//! tab's toggle.

use slack_core::*;
use slack_store::{ConversationKind, ConversationRecord, Store, UserRecord};

mod search_support;
use search_support::*;

/// A core whose cache holds `people` as (id, handle, display name), none loaded yet.
async fn with_cached(people: &[(&str, &str, &str)]) -> Run {
    let store = Store::open_in_memory().unwrap();
    let records: Vec<UserRecord> = people
        .iter()
        .map(|&(id, name, shown)| UserRecord {
            id: id.into(),
            name: name.into(),
            display_name: shown.into(),
            ..UserRecord::default()
        })
        .collect();
    store.put_users(&records).unwrap();
    start_on(store, MediaOptions::default(), Shared::default()).await
}

/// What the composer writes for a DM's person, on the view launch publishes from the cache:
/// no search or picker has read the cached people yet.
#[tokio::test(start_paused = true)]
async fn a_cached_person_shares_a_name_from_launch() {
    let store = Store::open_in_memory().unwrap();
    let sam = |id: &str, name: &str| UserRecord {
        id: id.into(),
        name: name.into(),
        display_name: "Sam".into(),
        ..UserRecord::default()
    };
    store
        .put_users(&[sam("U9", "sam.n"), sam("U3", "sam.t")])
        .unwrap();
    store
        .put_conversations(&[ConversationRecord {
            id: "D9".into(),
            name: String::new(),
            kind: ConversationKind::Im,
            is_private: true,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: Some("U9".into()),
            mpim_members: Vec::new(),
            last_read: None,
        }])
        .unwrap();
    let fake = Fake(Default::default());
    let media = MediaOptions::default();
    let core = Core::start_in_runtime(store, fake, chrono_tz::UTC, media, || {});
    // Nothing awaited: the sync has not run.
    let v = core.view();
    let mut rows = v.sections.iter().flat_map(|s| &s.rows);
    let row = rows.find(|r| r.id == "D9").expect("the DM");
    assert_eq!(row.search_name, "U9");
}

async fn people(r: &Run, text: &str) -> Vec<PickOption> {
    r.core
        .send(Command::SearchPeopleOptions { text: text.into() });
    r.barrier().await;
    let s = r.found(|_| true).await;
    let found = s.people_options.expect("options");
    assert_eq!(found.text, text);
    found.options.to_vec()
}

/// Picks `option` in `query` and returns the query and the call it makes.
async fn pick(r: &Run, query: &str, option: &PickOption) -> (String, Vec<String>) {
    let today = chrono::NaiveDate::default();
    let next = set_filter(query, option.edit.clone(), today);
    r.s.take();
    r.core.send(Command::RefineSearch {
        query: next.clone(),
        sort: SearchSort::Relevant,
    });
    r.barrier().await;
    r.found(|s| s.query == next && s.current().status == SearchStatus::Done)
        .await;
    (next, r.s.take())
}

fn chip(s: &SearchView, kind: FilterKind) -> Option<&str> {
    let chip = s.chips.iter().find(|c| c.kind == kind);
    chip.and_then(|c| c.value.as_deref())
}

#[tokio::test(start_paused = true)]
async fn picking_a_cached_person_sends_their_id() {
    let r = with_cached(&[("U7", "zoe", "Zoe")]).await;
    r.search("lunch", SearchTab::Messages, 1).await;
    let found = people(&r, "zo").await;
    assert_eq!(found.len(), 1);
    assert!(!found[0].checked);
    let (query, calls) = pick(&r, "lunch", &found[0]).await;
    assert_eq!(query, "lunch from:@Zoe");
    assert_eq!(calls, ["messages from:<@U7> lunch|1"]);
    let s = r.found(|_| true).await;
    assert_eq!(chip(&s, FilterKind::From), Some("Zoe"));
    // Checked now, and picking it again clears.
    let again = people(&r, "zo").await;
    assert!(again[0].checked);
    let cleared = set_filter(&query, again[0].edit.clone(), Default::default());
    assert_eq!(cleared, "lunch");
}

#[tokio::test(start_paused = true)]
async fn picking_one_of_two_same_names_sends_the_right_id() {
    let cached = [("U7", "alex.a", "Alex"), ("U8", "alex.b", "Alex")];
    for id in ["U7", "U8"] {
        let r = with_cached(&cached).await;
        r.search("lunch", SearchTab::Messages, 1).await;
        let found = people(&r, "alex").await;
        let option = found.iter().find(|o| o.id == id).unwrap();
        let (query, calls) = pick(&r, "lunch", option).await;
        assert_eq!(query, format!("lunch from:@{id}"));
        assert_eq!(calls, [format!("messages from:<@{id}> lunch|1")]);
        let found = people(&r, "alex").await;
        let checked: Vec<_> = found.iter().filter(|o| o.checked).map(|o| &o.id).collect();
        assert_eq!(checked, [id]);
    }
}

#[tokio::test(start_paused = true)]
async fn ambiguous_name_writes_the_id() {
    // The second has no handle of their own to fall back on.
    let r = with_cached(&[("U7", "alex", "Alex"), ("U8", "", "Alex")]).await;
    r.search("lunch", SearchTab::Messages, 1).await;
    let found = people(&r, "alex").await;
    let option = found.iter().find(|o| o.id == "U8").unwrap();
    let (query, calls) = pick(&r, "lunch", option).await;
    assert_eq!(query, "lunch from:@U8");
    assert_eq!(calls, ["messages from:<@U8> lunch|1"]);
    let s = r.found(|_| true).await;
    assert_eq!(chip(&s, FilterKind::From), Some("Alex"));
}

#[tokio::test(start_paused = true)]
async fn blank_people_options_list_me_first_and_the_latest_text_stays() {
    let r = with_cached(&[("U7", "zoe", "Zoe")]).await;
    r.search("lunch", SearchTab::Messages, 1).await;
    let found = people(&r, "").await;
    assert_eq!(found[0].name, "Me");
    assert_eq!(found[0].id, "U0");
    r.core
        .send(Command::SearchPeopleOptions { text: "z".into() });
    let found = people(&r, "zo").await;
    assert_eq!(found.iter().map(|o| &*o.name).collect::<Vec<_>>(), ["Zoe"]);
}

#[tokio::test(start_paused = true)]
async fn place_options_check_the_typed_channel() {
    let r = start().await;
    r.search("lunch in:#general", SearchTab::Messages, 1).await;
    let v = r.until(|v| v.search.is_some()).await;
    let found = v.place_options("");
    let line = |o: &PickOption| (o.name.clone(), o.prefix, o.private, o.checked);
    assert_eq!(
        found.iter().map(line).collect::<Vec<_>>(),
        [
            ("general".to_string(), "#", false, true),
            ("plan-secret".to_string(), "", true, false),
        ]
    );
    let today = Default::default();
    let q = "lunch in:#general";
    assert_eq!(set_filter(q, found[0].edit.clone(), today), "lunch");
    assert_eq!(
        set_filter(q, found[1].edit.clone(), today),
        "lunch in:#plan-secret"
    );
}

async fn only_mine(r: &Run, on: bool) -> SearchView {
    r.core.send(Command::SearchOnlyMine(on));
    r.barrier().await;
    r.found(|_| true).await
}

fn active(s: &SearchView) -> bool {
    s.chips
        .iter()
        .any(|c| c.kind == FilterKind::OnlyMine && c.active)
}

#[tokio::test(start_paused = true)]
async fn only_mine_filters_channels() {
    let r = start().await;
    r.search("plan", SearchTab::Channels, 1).await;
    r.s.take();
    let s = only_mine(&r, true).await;
    assert_eq!(channel_rows(&s), [("plan-secret", true)]);
    assert!(active(&s));
    assert!(r.s.take().is_empty(), "nothing is asked");
    // Kept by another query.
    let s = r.search("general", SearchTab::Channels, 1).await;
    assert!(active(&s));
    assert_eq!(channel_rows(&s), [("general", true)]);
}

#[tokio::test(start_paused = true)]
async fn only_mine_rebuilds_rows_and_count() {
    let r = start().await;
    let all = r.search("plan", SearchTab::Channels, 1).await;
    assert_eq!(all.tabs.channels.state.total, Some(3));
    let s = only_mine(&r, true).await;
    assert_eq!(s.tabs.channels.rows.len(), 1);
    assert_eq!(s.tabs.channels.state.total, Some(1));
    let s = only_mine(&r, false).await;
    assert_eq!(s.tabs.channels.rows, all.tabs.channels.rows);
    assert_eq!(s.tabs.channels.state.total, Some(3));
}

const TWO: [(&str, &str, &str); 2] = [("U7", "zoe", "Zoe"), ("U8", "amy", "Amy")];

/// The row of `id` in the From picker over `query`, and what it makes of `draft`.
async fn edited(query: &str, id: &str, draft: &str) -> String {
    let r = with_cached(&TWO).await;
    r.search(query, SearchTab::Messages, 1).await;
    let found = people(&r, "").await;
    let found = match found.iter().any(|o| o.id == id) {
        true => found,
        false => people(&r, if id == "U7" { "zoe" } else { "amy" }).await,
    };
    let option = found.iter().find(|o| o.id == id).expect("listed");
    set_filter(draft, option.edit.clone(), Default::default())
}

#[tokio::test(start_paused = true)]
async fn unchecking_a_person_keeps_the_others_of_a_draft() {
    let draft = "x from:@Zoe from:@Amy";
    assert_eq!(edited("x from:@Zoe", "U7", draft).await, "x from:@Amy");
}

#[tokio::test(start_paused = true)]
async fn unchecking_a_person_keeps_negations() {
    let q = "x -from:@Amy from:@Zoe";
    assert_eq!(edited(q, "U7", q).await, "x -from:@Amy");
}

#[tokio::test(start_paused = true)]
async fn picking_a_person_drops_only_their_own_negation() {
    let q = "x -from:@zoe -from:@Amy";
    assert_eq!(edited(q, "U7", q).await, "x -from:@Amy from:@Zoe");
}

#[tokio::test(start_paused = true)]
async fn a_has_row_says_on_or_off_whatever_the_draft_holds() {
    let r = start().await;
    for (ran, draft, want) in [
        ("the", "the has:link", "the has:link"),
        ("the has:link", "the", "the"),
    ] {
        let s = r.search(ran, SearchTab::Messages, 1).await;
        let has = s.chips.iter().find(|c| c.kind == FilterKind::Has);
        let link = &has.expect("chip").choices[0];
        assert_eq!(
            set_filter(draft, link.edit.clone(), Default::default()),
            want
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_range_with_no_day_in_it_names_both_bounds() {
    let r = start().await;
    for after in ["2001-12-17", "2001-12-20"] {
        let q = format!("after:{after} before:2001-12-18");
        let s = r.search(&q, SearchTab::Messages, 1).await;
        let day = &after[8..];
        let want = format!("After Dec {day}, 2001, before Dec 18, 2001");
        assert_eq!(chip(&s, FilterKind::Date), Some(want.as_str()));
    }
}

#[tokio::test(start_paused = true)]
async fn blank_channels_offer_no_filter() {
    let r = start().await;
    r.search("plan", SearchTab::Channels, 1).await;
    r.core.send(Command::RefineSearch {
        query: String::new(),
        sort: SearchSort::Relevant,
    });
    r.barrier().await;
    let s = r.found(|s| s.query.is_empty()).await;
    assert!(s.chips.is_empty());
}
