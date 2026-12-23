//! The open menu of an app's control (#103): its rows, its searches and its picks, against the
//! shared fake source with paused tokio time. No network.

mod pins_support;

use pins_support::*;
use serde_json::{Value, json};
use slack_api::{ChannelInfo, Event, Message, User};
use slack_core::interact::menu::{MenuRow, MenuState, OpenMenu};
use slack_core::interact::{Choice, ControlId, OptionKey};
use slack_core::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;
use tokio::sync::oneshot;

fn plain(t: &str) -> Value {
    json!({"type": "plain_text", "text": t})
}

fn opt(v: &str) -> Value {
    json!({"text": plain(v), "value": v})
}

const SIZE: usize = 0;
const PROJECT: usize = 1;
const TAGS: usize = 2;
const WHO: usize = 3;
const WHERE: usize = 4;
const PRIVATE: usize = 5;
const TWO: usize = 6;
const LEGACY: usize = 7;

fn app_message(tag: &str) -> Message {
    serde_json::from_value(json!({
        "type": "message", "subtype": "bot_message", "text": "Order", "ts": T4,
        "bot_id": "B1", "app_id": "A1", "username": "Shop",
        "blocks": [{"type": "actions", "block_id": "b", "elements": [
            {"type": "static_select", "action_id": "size", "option_groups": [
                {"label": plain("Cups"), "options": [opt("Small cup"), opt("Large cup")]},
                {"label": plain("Bags"), "options": [opt("Small bag")]}]},
            {"type": "external_select", "action_id": "project", "min_query_length": 2},
            {"type": "multi_external_select", "action_id": "tags", "min_query_length": 1,
                "initial_options": [opt(tag)]},
            {"type": "users_select", "action_id": "who"},
            {"type": "conversations_select", "action_id": "where"},
            {"type": "conversations_select", "action_id": "private",
                "filter": {"include": ["im"]}},
            {"type": "multi_static_select", "action_id": "two", "max_selected_items": 2,
                "options": [opt("a"), opt("b"), opt("c")],
                "confirm": {"title": plain("Sure?"), "text": plain("Sure"),
                    "confirm": plain("Yes"), "deny": plain("No")}},
        ]}],
        "attachments": [{"id": 1, "callback_id": "cb", "fallback": "f", "actions": [
            {"id": "1", "name": "old", "type": "select", "text": "Pick",
                "data_source": "external", "min_query_length": 0}]}],
    }))
    .unwrap()
}

async fn start_app(on: bool, s: Shared) -> Run {
    s.app_actions.store(on, Ordering::SeqCst);
    s.history.lock().unwrap()[3] = app_message("Beta");
    let r = start(s).await;
    r.open("C1").await;
    r.settle().await;
    r
}

fn id(r: &Run, at: usize) -> ControlId {
    let v = r.core.view();
    let m = v.messages.iter().find(|m| m.ts == T4).unwrap();
    let blocks = m
        .blocks
        .iter()
        .chain(m.attachments.iter().flat_map(|a| &a.blocks));
    let controls = blocks.filter_map(|b| match b {
        BlockRow::Actions(list) => Some(list),
        _ => None,
    });
    let c = controls.flatten().nth(at).unwrap();
    c.control.id.clone().unwrap()
}

/// Types `query` in the menu of control `at` and lets typing rest.
async fn search(r: &Run, at: usize, query: &str) -> Arc<OpenMenu> {
    let id = id(r, at);
    r.send(Command::SearchControlOptions {
        id,
        query: query.into(),
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
    menu(r)
}

fn menu(r: &Run) -> Arc<OpenMenu> {
    r.core.view().control_menu.clone().expect("an open menu")
}

fn rows(m: &OpenMenu) -> Vec<&MenuRow> {
    match &m.state {
        MenuState::Ready(groups) => groups.iter().flat_map(|g| &g.rows).collect(),
        s => panic!("no rows: {s:?}"),
    }
}

fn text(spans: &[Span]) -> &str {
    match spans {
        [Span::Text { text, .. }] => text,
        s => panic!("{s:?}"),
    }
}

fn labels(m: &OpenMenu) -> Vec<&str> {
    rows(m).iter().map(|r| text(&r.label)).collect()
}

async fn toggle(r: &Run, label: &str) -> Arc<OpenMenu> {
    let m = menu(r);
    let row = rows(&m).into_iter().find(|r| text(&r.label) == label);
    r.send(Command::ToggleControlOption {
        id: m.id.clone(),
        key: row.unwrap().key.clone(),
    });
    r.settle().await;
    menu(r)
}

async fn send(r: &Run, m: &OpenMenu, choice: Choice) {
    r.send(Command::UseControl {
        id: m.id.clone(),
        stamp: m.stamp,
        choice,
    });
    r.settle().await;
}

async fn close(r: &Run, send: bool, confirmed: bool) {
    r.send(Command::CloseControlMenu { send, confirmed });
    r.settle().await;
}

fn asked(r: &Run) -> Vec<String> {
    r.s.suggest_calls.lock().unwrap().clone()
}

/// The values the last use sent, from `selected_option(s)`.
fn sent(r: &Run) -> Vec<String> {
    let action = r.s.presses.lock().unwrap().last().unwrap().action.0.clone();
    let action: Value = serde_json::from_str(&action).unwrap();
    let one = [action["selected_option"].clone()];
    let list = action["selected_options"].as_array();
    list.map_or(&one[..], |l| l)
        .iter()
        .map(|o| o["value"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(start_paused = true)]
async fn own_options_filter_here_under_their_headings() {
    let r = start_app(true, Shared::plain()).await;
    let all = search(&r, SIZE, "").await;
    assert_eq!(labels(&all), ["Small cup", "Large cup", "Small bag"]);
    let m = search(&r, SIZE, " SMALL ").await;
    let MenuState::Ready(groups) = &m.state else {
        panic!("{:?}", m.state);
    };
    let headings: Vec<_> = groups.iter().map(|g| g.heading.as_deref()).collect();
    assert_eq!(headings, [Some("Cups"), Some("Bags")]);
    // A filtered row still names its own place.
    let bag = &groups[1].rows[0];
    assert_eq!(bag.choice, Choice::Options(vec![OptionKey::Own(2)]));
    // A heading without rows goes.
    let m = search(&r, SIZE, "large").await;
    assert!(matches!(&m.state, MenuState::Ready(g) if g.len() == 1));
    assert_eq!(search(&r, SIZE, "huge").await.state, MenuState::Empty);
    assert!(asked(&r).is_empty());
}

#[tokio::test(start_paused = true)]
async fn external_options_wait_for_the_length_and_for_typing_to_rest() {
    let r = start_app(true, Shared::plain()).await;
    let short = search(&r, PROJECT, " a ").await;
    assert_eq!(short.state, MenuState::TooShort(2));
    assert!(asked(&r).is_empty());
    for q in ["al", "alp", "alph"] {
        r.send(Command::SearchControlOptions {
            id: id(&r, PROJECT),
            query: q.into(),
        });
        r.settle().await;
    }
    assert_eq!(menu(&r).state, MenuState::Loading);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(asked(&r), ["alph"]);
    let m = menu(&r);
    assert_eq!(labels(&m), ["Alpha"]);
    // Picked from a search: the app gets its option back, and the closed menu is gone.
    send(&r, &m, rows(&m)[0].choice.clone()).await;
    assert_eq!(sent(&r), ["Alpha"]);
    assert!(r.core.view().control_menu.is_none());
}

#[tokio::test(start_paused = true)]
async fn a_late_answer_is_dropped_and_a_failure_can_be_asked_again() {
    let r = start_app(true, Shared::plain()).await;
    let (late, gate) = oneshot::channel();
    let (fails, failing) = oneshot::channel();
    r.s.suggest_gates.lock().unwrap().extend([gate, failing]);
    search(&r, PROJECT, "al").await;
    // The second search is out while the first still waits.
    let m = search(&r, PROJECT, "be").await;
    assert_eq!(asked(&r), ["al", "be"]);
    assert_eq!(m.state, MenuState::Loading);
    late.send(true).unwrap();
    r.settle().await;
    assert_eq!(menu(&r).state, MenuState::Loading);
    fails.send(false).unwrap();
    r.settle().await;
    assert_eq!(menu(&r).state, MenuState::Failed);
    assert_eq!(labels(&*search(&r, PROJECT, "be").await), ["Beta"]);
    // Nor does an answer open a closed menu again.
    let (late, gate) = oneshot::channel();
    r.s.suggest_gates.lock().unwrap().push_back(gate);
    search(&r, PROJECT, "alder").await;
    close(&r, false, false).await;
    late.send(true).unwrap();
    r.settle().await;
    assert!(r.core.view().control_menu.is_none());
}

/// The last toggle is in no view when the menu closes: core sends what it holds.
#[tokio::test(start_paused = true)]
async fn closing_sends_a_pick_made_just_before() {
    let r = start_app(true, Shared::plain()).await;
    search(&r, TAGS, "alp").await;
    let m = menu(&r);
    r.send(Command::ToggleControlOption {
        id: m.id.clone(),
        key: rows(&m)[0].key.clone(),
    });
    close(&r, true, false).await;
    assert_eq!(sent(&r), ["Beta", "Alpha"]);
    assert_eq!(r.s.presses.lock().unwrap().len(), 1);
    assert!(r.core.view().control_menu.is_none());
    // A closed menu sends nothing more.
    close(&r, true, false).await;
    assert_eq!(r.s.presses.lock().unwrap().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn closing_sends_a_control_with_a_confirm_only_once_confirmed() {
    let r = start_app(true, Shared::plain()).await;
    for confirmed in [false, true] {
        search(&r, TWO, "").await;
        toggle(&r, "a").await;
        close(&r, true, confirmed).await;
        assert_eq!(r.s.presses.lock().unwrap().len(), usize::from(confirmed));
        // Unasked, the menu stays for the confirm; Cancel closes it.
        if !confirmed {
            assert!(menu(&r).asking);
            close(&r, false, false).await;
        }
    }
    assert_eq!(sent(&r), ["a"]);
}

/// Each search gives its options other keys: the picks of all of them are kept and sent, and
/// an option found twice is one pick.
#[tokio::test(start_paused = true)]
async fn picks_of_several_searches_go_together() {
    let r = start_app(true, Shared::plain()).await;
    let m = search(&r, TAGS, "").await;
    assert_eq!(m.state, MenuState::TooShort(1));
    assert_eq!(m.picked.len(), 1);
    search(&r, TAGS, "alp").await;
    toggle(&r, "Alpha").await;
    search(&r, TAGS, "ald").await;
    let m = toggle(&r, "Alder").await;
    assert!(m.changed);
    // Found again: marked, and taken away by one toggle, also the message's own pick.
    let m = search(&r, TAGS, "a").await;
    assert_eq!(labels(&m), ["Alpha", "Alder", "Beta"]);
    assert!(rows(&m).iter().all(|r| r.selected));
    let m = toggle(&r, "Beta").await;
    let picked: Vec<_> = m.picked.iter().map(|p| p.label.as_str()).collect();
    assert_eq!(picked, ["Alpha", "Alder"]);
    send(&r, &m, m.choice.clone()).await;
    assert_eq!(sent(&r), ["Alpha", "Alder"]);
    // The sent choice still has its options when the menu opens again.
    let m = search(&r, TAGS, "ald").await;
    assert_eq!(m.picked.len(), 2);
    assert!(!m.changed && rows(&m)[0].selected);
}

#[tokio::test(start_paused = true)]
async fn a_multi_menu_takes_no_more_than_its_maximum() {
    let r = start_app(true, Shared::plain()).await;
    search(&r, TWO, "").await;
    toggle(&r, "a").await;
    let m = toggle(&r, "b").await;
    let enabled: Vec<_> = rows(&m).iter().map(|r| r.enabled).collect();
    assert_eq!(enabled, [true, true, false]);
    assert_eq!(toggle(&r, "c").await.picked.len(), 2);
    let m = toggle(&r, "a").await;
    assert!(rows(&m).iter().all(|r| r.enabled));
    // Back to what the control has: nothing to send.
    let m = toggle(&r, "b").await;
    assert_eq!((m.changed, &m.choice), (false, &Choice::Cleared));
}

#[tokio::test(start_paused = true)]
async fn people_from_here_and_from_slack_show_once() {
    let s = Shared::plain();
    let user = |id: &str, name: &str, is_bot| User {
        id: id.into(),
        name: name.to_lowercase(),
        display_name: Some(name.into()),
        is_bot,
        ..Default::default()
    };
    *s.edge_users.lock().unwrap() = Some(vec![
        user("U1", "Ann", false),
        user("U9", "Annika", false),
        user("U8", "Annbot", true),
    ]);
    let r = start_app(true, s).await;
    let m = search(&r, WHO, "").await;
    assert!(labels(&m).contains(&"Ann"));
    assert!(r.s.edge_calls.lock().unwrap().is_empty());
    let m = search(&r, WHO, "ann").await;
    assert_eq!(labels(&m), ["Ann", "Annika"]);
    let row = rows(&m)[1];
    assert_eq!(row.choice, Choice::Users(vec!["U9".into()]));
    assert!(row.lead.is_some());
}

#[tokio::test(start_paused = true)]
async fn conversations_follow_the_filter_and_show_once() {
    let s = Shared::plain();
    let listed = |id: &str, name: &str, archived| ChannelInfo {
        id: id.into(),
        name: name.into(),
        is_private: false,
        is_archived: archived,
        is_member: false,
        num_members: None,
        topic: None,
        purpose: None,
        created: None,
    };
    *s.browse.lock().unwrap() = vec![
        listed("C1", "general", false),
        listed("C2", "random", false),
        listed("C3", "old", true),
    ];
    let r = start_app(true, s).await;
    let mut all = labels(&*search(&r, WHERE, "").await)
        .iter()
        .map(|l| l.to_string())
        .collect::<Vec<_>>();
    all.sort();
    assert_eq!(all, ["Ann", "general", "random"]);
    assert_eq!(labels(&*search(&r, WHERE, "gen").await), ["general"]);
    assert_eq!(labels(&*search(&r, PRIVATE, "").await), ["Ann"]);
}

#[tokio::test(start_paused = true)]
async fn a_legacy_menu_asks_through_its_own_call() {
    let r = start_app(true, Shared::plain()).await;
    let m = search(&r, LEGACY, "be").await;
    assert_eq!(asked(&r), ["be"]);
    send(&r, &m, rows(&m)[0].choice.clone()).await;
    assert!(r.s.presses.lock().unwrap().is_empty());
    let sent = r.s.legacy_presses.lock().unwrap()[0].payload.0.clone();
    let sent: Value = serde_json::from_str(&sent).unwrap();
    assert_eq!(
        sent["actions"][0]["selected_options"],
        json!([{"value": "Beta"}])
    );
}

/// The app edits its message under an open menu: a changed control closes it, as its picks may
/// not exist any more.
#[tokio::test(start_paused = true)]
async fn a_changed_control_closes_its_menu() {
    let r = start_app(true, Shared::plain()).await;
    let edit = |tag: &str| {
        r.event(Event::MessageChanged {
            channel: "C1".into(),
            message: app_message(tag),
        });
    };
    search(&r, SIZE, "").await;
    edit("Alpha");
    r.settle().await;
    menu(&r);
    search(&r, TAGS, "").await;
    edit("Alder");
    r.settle().await;
    assert!(r.core.view().control_menu.is_none());
}

#[tokio::test(start_paused = true)]
async fn switched_off_opens_and_asks_nothing() {
    let on = start_app(true, Shared::plain()).await;
    let r = start_app(false, Shared::plain()).await;
    for at in [SIZE, PROJECT, WHO, WHERE] {
        r.send(Command::SearchControlOptions {
            id: id(&on, at),
            query: "alpha".into(),
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(r.core.view().control_menu.is_none());
    }
    assert!(asked(&r).is_empty() && r.s.edge_calls.lock().unwrap().is_empty());
}

/// A search is the first call to tell when the session ended.
#[tokio::test(start_paused = true)]
async fn a_search_with_an_ended_session_signs_out() {
    for (at, query) in [(PROJECT, "al"), (WHO, "ann")] {
        let r = start_app(true, Shared::plain()).await;
        *r.s.press_error.lock().unwrap() = Some("invalid_auth");
        r.send(Command::SearchControlOptions {
            id: id(&r, at),
            query: query.into(),
        });
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(r.core.view().status, Status::SignedOut { by_user: false });
    }
}
