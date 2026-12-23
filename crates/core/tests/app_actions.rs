//! Using the controls of ordinary app messages (#103), against the shared fake source with
//! paused tokio time. No network.

mod pins_support;

use pins_support::*;
use serde_json::{Value, json};
use slack_api::{Container, Event, GatewayEvent, Message};
use slack_core::interact::control::Control;
use slack_core::interact::{Choice, OptionKey};
use slack_core::*;
use std::sync::atomic::Ordering;
use std::time::Duration;

const REFUSED: &str = "The app didn't respond";
const UNSURE: &str = "No answer yet. The app may still have run this";

fn plain(t: &str) -> Value {
    json!({"type": "plain_text", "text": t})
}

fn opt(v: &str) -> Value {
    json!({"text": plain(v), "value": v})
}

/// The app's message T4: a button `go`, a menu `size` on "S" of S, M, L, checkboxes `tick` and
/// an overflow `more`; in an attachment a legacy button `old` and a legacy menu `pick`.
fn app_message(title: &str) -> Message {
    let sizes = [opt("S"), opt("M"), opt("L")];
    serde_json::from_value(json!({
        "type": "message", "subtype": "bot_message", "text": "Order", "ts": T4,
        "bot_id": "B1", "app_id": "A1", "username": "Shop",
        "blocks": [
            {"type": "section", "block_id": "s", "text": plain(title)},
            {"type": "actions", "block_id": "b", "elements": [
                {"type": "button", "action_id": "go", "text": plain("Go"), "value": title},
                {"type": "static_select", "action_id": "size", "options": sizes,
                    "initial_option": opt("S")},
                {"type": "checkboxes", "action_id": "tick", "options": [opt("a"), opt("b")]},
                {"type": "overflow", "action_id": "more", "options": [opt("x"), opt("y")]},
            ]},
        ],
        "attachments": [{"id": 1, "callback_id": "cb", "fallback": "f", "actions": [
            {"id": "1", "name": "old", "type": "button", "text": "Old", "value": "v"},
            {"id": "2", "name": "pick", "type": "select", "text": "Pick",
                "options": [{"text": "One", "value": "1"}, {"text": "Two", "value": "2"}]},
        ]}],
    }))
    .unwrap()
}

const GO: usize = 0;
const SIZE: usize = 1;
const TICK: usize = 2;
const MORE: usize = 3;
const OLD: usize = 4;
const PICK: usize = 5;

/// The controls of `m`, those of its attachments last.
fn controls(m: &MessageRow) -> Vec<Control> {
    m.blocks
        .iter()
        .chain(m.attachments.iter().flat_map(|a| &a.blocks))
        .filter_map(|b| match b {
            BlockRow::Actions(list) => Some(list),
            _ => None,
        })
        .flatten()
        .map(|c| (*c.control).clone())
        .collect()
}

/// The controls of the app's message as the channel list shows them.
fn shown(v: &ViewState) -> Vec<Control> {
    v.messages
        .iter()
        .find(|m| m.ts == T4)
        .map_or_else(Vec::new, |m| controls(m))
}

fn now(r: &Run) -> Vec<Control> {
    shown(&r.core.view())
}

/// The chosen texts of control `at`.
fn chosen(list: &[Control], at: usize) -> Vec<String> {
    let s = list[at].selected.as_ref();
    s.map_or_else(Vec::new, |s| s.texts.clone())
}

fn busy(r: &Run) -> bool {
    let list = now(r);
    let busy = list[0].busy;
    assert!(list.iter().all(|c| c.busy == busy && c.enabled != busy));
    busy
}

fn pick(keys: &[usize]) -> Choice {
    Choice::Options(keys.iter().map(|i| OptionKey::Own(*i)).collect())
}

fn use_of(c: &Control, choice: Choice) -> Command {
    Command::UseControl {
        id: c.id.clone().unwrap(),
        stamp: c.stamp.unwrap(),
        choice,
    }
}

async fn start_app(on: bool) -> Run {
    let s = Shared::plain();
    s.app_actions.store(on, Ordering::SeqCst);
    s.history.lock().unwrap()[3] = app_message("one");
    let r = start(s).await;
    r.open("C1").await;
    r.settle().await;
    r
}

async fn uses(r: &Run, at: usize, choice: Choice) {
    r.send(use_of(&now(r)[at], choice));
    r.settle().await;
}

fn calls(r: &Run) -> usize {
    r.s.presses.lock().unwrap().len() + r.s.legacy_presses.lock().unwrap().len()
}

fn edit(r: &Run, message: Message) {
    r.event(Event::MessageChanged {
        channel: "C1".into(),
        message,
    });
}

fn read(v: &str) -> Value {
    serde_json::from_str(v).unwrap()
}

#[tokio::test(start_paused = true)]
async fn switch_off_disables_the_controls_and_sends_nothing() {
    let on = start_app(true).await;
    let r = start_app(false).await;
    let list = now(&r);
    assert_eq!(list.len(), 6);
    assert!(list.iter().all(|c| c.id.is_none() && !c.enabled));
    // Even when asked.
    r.send(use_of(&now(&on)[GO], Choice::Press));
    r.settle().await;
    assert_eq!(calls(&r), 0);
}

/// Every use sends its element once, with the message's other choices as state.
#[tokio::test(start_paused = true)]
async fn each_use_is_one_call() {
    let r = start_app(true).await;
    assert!(now(&r).iter().all(|c| c.enabled));
    uses(&r, SIZE, pick(&[1])).await;
    uses(&r, TICK, pick(&[0])).await;
    uses(&r, GO, Choice::Press).await;
    let sent = r.s.presses.lock().unwrap().clone();
    assert_eq!(sent.len(), 3);
    assert_eq!(read(&sent[0].action.0)["selected_option"], opt("M"));
    assert_eq!(
        read(&sent[1].action.0)["selected_options"],
        json!([opt("a")])
    );
    let go = &sent[2];
    assert_eq!(
        read(&go.action.0),
        json!({"type": "button", "action_id": "go", "block_id": "b", "text": plain("Go"),
            "value": "one"})
    );
    assert_eq!(
        read(&go.state.0)["values"]["b"],
        json!({"size": {"type": "static_select", "selected_option": opt("M")},
            "tick": {"type": "checkboxes", "selected_options": [opt("a")]}})
    );
    assert_eq!(
        (
            go.app.bot_id.as_str(),
            go.app.app_id.as_deref(),
            go.app.team_id.as_str()
        ),
        ("B1", Some("A1"), "T1")
    );
    let place = Container::Message {
        channel: "C1".into(),
        ts: T4.into(),
        ephemeral: false,
    };
    assert!(go.container == place);
    // No two calls share a token.
    assert!(sent[0].client_token != sent[1].client_token);
    assert!(sent[1].client_token != go.client_token);
}

#[tokio::test(start_paused = true)]
async fn legacy_actions_go_through_their_own_call() {
    let r = start_app(true).await;
    uses(&r, PICK, pick(&[1])).await;
    assert_eq!(chosen(&now(&r), PICK), ["Two"]);
    uses(&r, OLD, Choice::Press).await;
    assert!(busy(&r));
    assert!(r.s.presses.lock().unwrap().is_empty());
    let sent = r.s.legacy_presses.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    let menu = read(&sent[0].payload.0);
    assert_eq!(
        menu["actions"][0]["selected_options"],
        json!([{"value": "2"}])
    );
    assert_eq!(
        (&menu["callback_id"], &menu["message_ts"]),
        (&json!("cb"), &json!(T4))
    );
    assert_eq!(
        (sent[1].bot_id.as_str(), sent[1].app_id.as_deref()),
        ("B1", Some("A1"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_use_while_one_is_on_its_way_is_ignored() {
    let r = start_app(true).await;
    let gate = r.s.press_gate.lock().await;
    let go = use_of(&now(&r)[GO], Choice::Press);
    let size = use_of(&now(&r)[SIZE], pick(&[2]));
    // Twice at once, then another control of the message.
    r.send(go.clone());
    r.send(go);
    r.send(size);
    r.settle().await;
    assert!(busy(&r));
    assert_eq!(chosen(&now(&r), SIZE), ["S"]);
    // An edit does not free the controls while the call is out.
    edit(&r, app_message("two"));
    r.settle().await;
    assert!(busy(&r));
    uses(&r, GO, Choice::Press).await;
    assert_eq!(calls(&r), 1);
    // The app's edit is there already: free on the answer.
    drop(gate);
    r.settle().await;
    assert!(!busy(&r));
}

#[tokio::test(start_paused = true)]
async fn a_failure_restores_the_earlier_choice_and_says_which() {
    let r = start_app(true).await;
    uses(&r, SIZE, pick(&[1])).await;
    for (n, (code, text)) in [("internal_error", REFUSED), ("stalled", UNSURE)]
        .into_iter()
        .enumerate()
    {
        *r.s.press_error.lock().unwrap() = Some(code);
        let gate = r.s.press_gate.lock().await;
        uses(&r, SIZE, pick(&[2])).await;
        assert_eq!(chosen(&now(&r), SIZE), ["L"]);
        drop(gate);
        r.settle().await;
        let v = r.core.view();
        assert_eq!(v.toast.as_ref().unwrap().text, text);
        assert_eq!(chosen(&shown(&v), SIZE), ["M"]);
        assert!(!busy(&r));
        // Never sent again by itself, also after a reconnect and a refetch.
        r.gateway(GatewayEvent::Disconnected {
            retry_in: Duration::from_secs(1),
        });
        r.gateway(GatewayEvent::Connected);
        r.send(Command::Refresh);
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert_eq!(calls(&r), 2 + n);
    }
    // A button is free at once after a failure.
    uses(&r, GO, Choice::Press).await;
    assert!(!busy(&r));
}

#[tokio::test(start_paused = true)]
async fn a_failure_after_an_edit_does_not_bring_the_old_choice_back() {
    let r = start_app(true).await;
    uses(&r, SIZE, pick(&[1])).await;
    *r.s.press_error.lock().unwrap() = Some("stalled");
    let gate = r.s.press_gate.lock().await;
    uses(&r, SIZE, pick(&[2])).await;
    edit(&r, app_message("two"));
    r.settle().await;
    drop(gate);
    r.settle().await;
    assert_eq!(chosen(&now(&r), SIZE), ["S"]);
}

#[tokio::test(start_paused = true)]
async fn a_dead_session_signs_out() {
    let r = start_app(true).await;
    *r.s.press_error.lock().unwrap() = Some("invalid_auth");
    uses(&r, GO, Choice::Press).await;
    let v = r.core.view();
    assert_eq!(v.status, Status::SignedOut { by_user: false });
    assert!(v.toast.is_none());
    // Nothing goes out on it any more.
    uses(&r, GO, Choice::Press).await;
    assert_eq!(calls(&r), 1);
}

#[tokio::test(start_paused = true)]
async fn a_button_waits_for_the_edit_or_five_seconds() {
    let r = start_app(true).await;
    for (at, choice) in [(GO, Choice::Press), (MORE, pick(&[1]))] {
        uses(&r, at, choice).await;
        // The call is answered; an overflow keeps no choice.
        assert!(busy(&r));
        assert!(now(&r)[at].selected.is_none());
        tokio::time::sleep(Duration::from_secs(4)).await;
        assert!(busy(&r));
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!busy(&r));
    }
    uses(&r, GO, Choice::Press).await;
    assert!(busy(&r));
    edit(&r, app_message("two"));
    r.settle().await;
    assert!(!busy(&r));
    // The first wait does not free a second press.
    tokio::time::sleep(Duration::from_secs(3)).await;
    uses(&r, GO, Choice::Press).await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(busy(&r));
}

#[tokio::test(start_paused = true)]
async fn a_menu_is_free_on_ok_and_keeps_its_choice() {
    let r = start_app(true).await;
    let again = use_of(&now(&r)[SIZE], pick(&[1]));
    r.send(again.clone());
    r.settle().await;
    assert!(!busy(&r));
    assert_eq!(chosen(&now(&r), SIZE), ["M"]);
    // The same choice once more is no new use.
    r.send(again);
    r.settle().await;
    assert_eq!(calls(&r), 1);
}

#[tokio::test(start_paused = true)]
async fn a_control_that_changed_since_sends_nothing() {
    let r = start_app(true).await;
    let old = now(&r);
    edit(&r, app_message("two"));
    r.settle().await;
    r.send(use_of(&old[GO], Choice::Press));
    r.settle().await;
    assert_eq!(calls(&r), 0);
    assert!(!busy(&r));
    // Another control of the edited message is still the one that was drawn.
    r.send(use_of(&old[MORE], pick(&[0])));
    r.settle().await;
    assert_eq!(calls(&r), 1);
    // The message is gone.
    r.event(Event::MessageDeleted {
        channel: "C1".into(),
        ts: T4.into(),
    });
    r.settle().await;
    r.send(use_of(&old[MORE], pick(&[0])));
    r.settle().await;
    assert_eq!(calls(&r), 1);
}

#[tokio::test(start_paused = true)]
async fn a_choice_survives_a_refetch_until_the_blocks_change() {
    let r = start_app(true).await;
    uses(&r, SIZE, pick(&[1])).await;
    // Another conversation and back, then a refetch.
    r.send(Command::OpenChannel("D1".into()));
    r.settle().await;
    r.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    r.send(Command::Refresh);
    r.settle().await;
    assert_eq!(chosen(&now(&r), SIZE), ["M"]);
    // The refetch brings an edit no event told of.
    r.s.history.lock().unwrap()[3] = app_message("two");
    r.send(Command::Refresh);
    r.settle().await;
    assert_eq!(chosen(&now(&r), SIZE), ["S"]);
    // And not back with the old blocks.
    edit(&r, app_message("one"));
    r.settle().await;
    assert_eq!(chosen(&now(&r), SIZE), ["S"]);
}

#[tokio::test(start_paused = true)]
async fn an_edit_of_a_message_not_loaded_drops_its_choice() {
    let r = start_app(true).await;
    uses(&r, SIZE, pick(&[1])).await;
    r.send(Command::OpenChannel("D1".into()));
    r.settle().await;
    edit(&r, app_message("two"));
    edit(&r, app_message("one"));
    r.settle().await;
    r.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    assert_eq!(chosen(&now(&r), SIZE), ["S"]);
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_comes_in_another_conversation_counts() {
    let r = start_app(true).await;
    *r.s.press_error.lock().unwrap() = Some("internal_error");
    let gate = r.s.press_gate.lock().await;
    uses(&r, SIZE, pick(&[1])).await;
    r.send(Command::OpenChannel("D1".into()));
    r.settle().await;
    drop(gate);
    r.settle().await;
    assert_eq!(r.core.view().toast.as_ref().unwrap().text, REFUSED);
    r.send(Command::OpenChannel("C1".into()));
    r.settle().await;
    assert_eq!(chosen(&now(&r), SIZE), ["S"]);
    assert!(!busy(&r));
    assert_eq!(calls(&r), 1);
}

#[tokio::test(start_paused = true)]
async fn thread_pane_and_list_show_the_same_state() {
    let r = start_app(true).await;
    r.send(Command::OpenThread {
        channel: "C1".into(),
        ts: T4.into(),
    });
    r.until(|v| v.thread.as_ref().is_some_and(|t| t.rows.len() == 4))
        .await;
    r.settle().await;
    let both = || {
        let v = r.core.view();
        let rows = &v.thread.as_ref().unwrap().rows;
        let thread = controls(rows.iter().find(|m| m.ts == T4).unwrap());
        assert_eq!(thread, shown(&v));
        thread
    };
    let gate = r.s.press_gate.lock().await;
    let before = r.core.view();
    r.send(use_of(&both()[SIZE], pick(&[1])));
    r.settle().await;
    assert!(both()[GO].busy);
    // Only that row is built again.
    let v = r.core.view();
    let same = |i: usize| std::sync::Arc::ptr_eq(&before.messages[i], &v.messages[i]);
    assert!(same(0) && same(1) && same(2) && !same(3));
    drop(gate);
    r.settle().await;
    assert_eq!(chosen(&both(), SIZE), ["M"]);
    edit(&r, app_message("two"));
    r.settle().await;
    assert_eq!(chosen(&both(), SIZE), ["S"]);
}

/// The pinned list draws the same message without live controls.
#[tokio::test(start_paused = true)]
async fn other_lists_keep_the_controls_disabled() {
    let r = start_app(true).await;
    *r.s.pins.lock().unwrap() = vec![pin(app_message("one"), "U1", 1)];
    r.send(Command::LoadPins {
        channel: "C1".into(),
    });
    let v = r
        .until(|v| v.pins.as_ref().is_some_and(|p| !p.rows.is_empty()))
        .await;
    let list = controls(&v.pins.as_ref().unwrap().rows[0]);
    assert!(list.len() == 6 && list.iter().all(|c| c.id.is_none() && !c.enabled));
}

#[tokio::test(start_paused = true)]
async fn sign_out_while_a_use_is_on_its_way_sends_no_more() {
    let r = start_app(true).await;
    let gate = r.s.press_gate.lock().await;
    let go = use_of(&now(&r)[GO], Choice::Press);
    r.send(go.clone());
    r.settle().await;
    r.send(Command::SignOut);
    r.send(go);
    r.settle().await;
    drop(gate);
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(calls(&r), 1);
    assert_eq!(r.core.view().status, Status::SignedOut { by_user: true });
}

/// The person an app preselected may be nobody seen so far, also in an edit.
#[tokio::test(start_paused = true)]
async fn a_preselected_person_is_looked_up() {
    let asks = |user: &str| -> Message {
        let who = json!({"type": "users_select", "action_id": "who", "initial_user": user});
        let old = json!({"name": "old", "type": "select", "data_source": "users",
            "selected_options": [{"value": format!("{user}1")}]});
        serde_json::from_value(json!({
            "type": "message", "subtype": "bot_message", "text": "Ask", "ts": T4, "bot_id": "B1",
            "blocks": [{"type": "actions", "block_id": "b", "elements": [who]}],
            "attachments": [{"id": 1, "callback_id": "cb", "fallback": "f", "actions": [old]}],
        }))
        .unwrap()
    };
    let s = Shared::plain();
    s.history.lock().unwrap()[3] = asks("U7");
    let r = start(s).await;
    r.open("C1").await;
    r.settle().await;
    let names = |r: &Run| [0, 1].map(|at| chosen(&now(r), at).join(", "));
    assert_eq!(names(&r), ["u7", "u71"]);
    edit(&r, asks("U8"));
    r.settle().await;
    assert_eq!(names(&r), ["u8", "u81"]);
}
