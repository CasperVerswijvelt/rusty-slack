//! The dialogs an app opens (#103): from the call that opens one to its submit, against the
//! shared fake source with paused tokio time. No network.

mod pins_support;

use pins_support::*;
use serde_json::{Value, json};
use slack_api::{
    ClientToken, CommandKind, DispatchOn, Error, Event, Message, SlashCommand, SubmitReply, View,
    ViewBlock, ViewOpened,
};
use slack_core::dialogs::view_data::{DialogRow, DialogView, InputField, Phase};
use slack_core::interact::control::Control;
use slack_core::interact::menu::{MenuRow, MenuState};
use slack_core::interact::{Choice, ControlId};
use slack_core::*;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

fn app_message() -> Message {
    let text = json!({"type": "plain_text", "text": "Go"});
    let go = json!({"type": "button", "action_id": "go", "text": text});
    serde_json::from_value(json!({
        "type": "message", "subtype": "bot_message", "text": "Order", "ts": T4,
        "bot_id": "B1", "app_id": "A1", "username": "Shop",
        "blocks": [{"type": "actions", "block_id": "b", "elements": [go]}],
    }))
    .unwrap()
}

fn shared(on: bool) -> Shared {
    let s = Shared::plain();
    s.app_actions.store(on, Ordering::SeqCst);
    s.history.lock().unwrap()[3] = app_message();
    s
}

async fn start_app(on: bool) -> Run {
    let r = start(shared(on)).await;
    r.open("C1").await;
    r.settle().await;
    r
}

/// Presses the message's button; the token of the call.
async fn press(r: &Run) -> ClientToken {
    let v = r.core.view();
    let m = v.messages.iter().find(|m| m.ts == T4).unwrap();
    let c = m.blocks.iter().find_map(|b| match b {
        BlockRow::Actions(list) => Some((*list[0].control).clone()),
        _ => None,
    });
    let c = c.unwrap();
    r.send(Command::UseControl {
        id: c.id.unwrap(),
        stamp: c.stamp.unwrap(),
        choice: Choice::Press,
    });
    r.settle().await;
    last_token(r)
}

fn last_token(r: &Run) -> ClientToken {
    let all = r.s.presses.lock().unwrap();
    all.last().unwrap().client_token.clone()
}

async fn event(r: &Run, e: ViewOpened) {
    r.event(Event::ViewOpened(Box::new(e)));
    r.settle().await;
}

/// A dialog `V1` with these blocks, opened by a press.
async fn start_dialog(blocks: Vec<ViewBlock>) -> Run {
    let r = start_app(true).await;
    let token = press(&r).await;
    event(&r, opened(&token, dialog("V1", blocks))).await;
    r
}

async fn start_form() -> Run {
    start_dialog(vec![ViewBlock::Input(line("q", None))]).await
}

fn shown(r: &Run) -> Option<Arc<DialogView>> {
    r.core.view().dialog.clone()
}

fn top(r: &Run) -> Arc<DialogView> {
    shown(r).expect("an open dialog")
}

async fn typed(r: &Run, id: ControlId, text: &str) {
    r.send(Command::SetDialogText {
        id,
        text: text.into(),
        count: 1,
    });
    r.settle().await;
}

async fn submit(r: &Run) {
    r.send(Command::SubmitDialog { key: top(r).key });
    r.settle().await;
}

async fn close(r: &Run, all: bool) {
    let key = top(r).key;
    r.send(Command::CloseDialog { key, all });
    r.settle().await;
}

fn submits(r: &Run) -> usize {
    r.s.views.submitted.lock().unwrap().len()
}

fn presses(r: &Run) -> usize {
    r.s.presses.lock().unwrap().len()
}

/// The text and the error of the field at `at`.
fn field(d: &DialogView, at: usize) -> (String, Option<String>) {
    match &d.rows[at] {
        DialogRow::Input(i) => match &i.field {
            InputField::Text(t) => (t.value.clone(), i.error.clone()),
            f => panic!("{f:?}"),
        },
        row => panic!("{row:?}"),
    }
}

fn control_at(d: &DialogView, at: usize) -> Control {
    match &d.rows[at] {
        DialogRow::Input(i) => match &i.field {
            InputField::Control(c) => (**c).clone(),
            f => panic!("{f:?}"),
        },
        DialogRow::Controls(list) => list[0].clone(),
        row => panic!("{row:?}"),
    }
}

async fn uses(r: &Run, at: usize, choice: Choice) {
    let c = control_at(&top(r), at);
    r.send(Command::UseControl {
        id: c.id.unwrap(),
        stamp: c.stamp.unwrap(),
        choice,
    });
    r.settle().await;
}

fn errors(text: &str) -> SubmitReply {
    SubmitReply::Errors([("q".to_string(), text.to_string())].into())
}

fn toast(r: &Run) -> Option<String> {
    r.core.view().toast.as_ref().map(|t| t.text.clone())
}

#[tokio::test(start_paused = true)]
async fn a_press_opens_a_dialog_that_submits_again_after_errors() {
    let r = start_form().await;
    let d = top(&r);
    assert_eq!((d.title.as_str(), d.depth), ("Order lunch", 1));
    let app = d.app.as_ref().unwrap();
    assert_eq!(app.name, "giphy", "from bots.info");
    assert!(app.icon.is_some());
    r.send(Command::WindowFocus(true));
    r.settle().await;
    assert!(Arc::ptr_eq(&d, &top(&r)), "nothing changed");

    // Refused here: nothing is sent.
    submit(&r).await;
    assert!(field(&top(&r), 0).1.is_some());
    assert_eq!(submits(&r), 0);

    typed(&r, in_dialog("V1", "q"), "soup").await;
    let answer = r.s.views.coming_submit();
    submit(&r).await;
    assert_eq!(top(&r).phase, Phase::Submitting);
    submit(&r).await;
    assert_eq!(submits(&r), 1, "one is on its way");
    answer.send(Ok(errors("Sold out"))).unwrap();
    r.settle().await;
    assert_eq!(top(&r).phase, Phase::Ready);
    assert_eq!(field(&top(&r), 0), ("soup".into(), Some("Sold out".into())));
    tokio::time::sleep(Duration::from_secs(60)).await;
    assert_eq!(submits(&r), 1, "never by itself");

    typed(&r, in_dialog("V1", "q"), "pie").await;
    let answer = r.s.views.coming_submit();
    submit(&r).await;
    answer.send(Ok(SubmitReply::Close)).unwrap();
    r.settle().await;
    assert!(shown(&r).is_none());
    let sent = r.s.views.submitted.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(state_of(&sent[1].state, "q")["value"], "pie");
    assert_ne!(sent[0].client_token, sent[1].client_token);
    assert!(r.s.views.closed.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_failed_submit_keeps_the_form() {
    let r = start_form().await;
    typed(&r, in_dialog("V1", "q"), "soup").await;
    let limited = Error::RateLimited {
        retry_after: Duration::from_secs(1),
    };
    for (e, text) in [
        (
            Error::Stalled,
            "No answer yet. The app may still have run this",
        ),
        (limited, "The app didn't respond"),
    ] {
        let before = submits(&r);
        let answer = r.s.views.coming_submit();
        submit(&r).await;
        answer.send(Err(e)).unwrap();
        tokio::time::sleep(Duration::from_secs(30)).await;
        assert_eq!(submits(&r), before + 1, "once");
        assert_eq!(top(&r).phase, Phase::Failed(text.into()));
        assert_eq!(field(&top(&r), 0).0, "soup");
        assert!(top(&r).submit_enabled);
    }
}

#[tokio::test(start_paused = true)]
async fn an_answer_after_closing_is_ignored() {
    let r = start_form().await;
    typed(&r, in_dialog("V1", "q"), "soup").await;
    let answer = r.s.views.coming_submit();
    submit(&r).await;
    close(&r, false).await;
    assert!(shown(&r).is_none());
    let closed = r.s.views.closed.lock().unwrap().clone();
    assert_eq!((closed.len(), closed[0].view_id.as_str()), (1, "V1"));
    let next = dialog("V2", vec![ViewBlock::Input(line("q", None))]);
    answer.send(Ok(SubmitReply::Push(Box::new(next)))).unwrap();
    r.settle().await;
    assert!(shown(&r).is_none());
}

#[tokio::test(start_paused = true)]
async fn a_late_click_does_not_reach_the_dialog_that_came_on_top() {
    let r = start_form().await;
    let below = top(&r).key;
    // The button of the message is free again.
    tokio::time::sleep(Duration::from_secs(6)).await;
    let token = press(&r).await;
    let mut second = dialog("V2", vec![ViewBlock::Input(line("q", None))]);
    second.previous_id = Some("V1".into());
    event(&r, opened(&token, second)).await;
    assert_eq!(top(&r).depth, 2);
    r.send(Command::CloseDialog {
        key: below,
        all: false,
    });
    r.send(Command::SubmitDialog { key: below });
    r.settle().await;
    assert_eq!(top(&r).depth, 2);
    assert_eq!(field(&top(&r), 0).1, None);

    close(&r, false).await;
    assert_eq!(top(&r).key, below);
    close(&r, true).await;
    assert!(shown(&r).is_none());
    let closed = r.s.views.closed.lock().unwrap().clone();
    assert_eq!(closed[1].root_id.as_deref(), Some("V1"));
}

#[tokio::test(start_paused = true)]
async fn only_a_call_of_this_client_opens_a_dialog() {
    let r = start_app(true).await;
    let token = press(&r).await;
    let blocks = || vec![ViewBlock::Input(line("q", None))];
    for wrong in [
        ViewOpened {
            client_token: None,
            ..opened(&token, dialog("V1", blocks()))
        },
        ViewOpened {
            view: None,
            ..opened(&ClientToken("web-1".into()), dialog("V1", blocks()))
        },
    ] {
        event(&r, wrong).await;
        assert!(shown(&r).is_none());
    }
    // Before the token check nothing is asked for.
    assert!(r.s.views.fetched.lock().unwrap().is_empty());
    r.event(updated(dialog("V1", blocks())));
    r.settle().await;
    assert!(shown(&r).is_none());
}

fn doc(t: &str) -> Doc {
    Doc {
        blocks: vec![DocBlock::Paragraph(vec![Inline::Text {
            text: t.into(),
            style: Style::default(),
        }])],
    }
}

#[tokio::test(start_paused = true)]
async fn a_slash_command_opens_its_dialog() {
    let s = shared(true);
    *s.commands.lock().unwrap() = Some(vec![SlashCommand {
        name: "/lunch".into(),
        desc: "Order".into(),
        usage: String::new(),
        kind: CommandKind::App,
        app_name: Some("Shop".into()),
        aliases: vec![],
        canonical_name: None,
        runnable_in_thread: true,
    }]);
    let r = start(s).await;
    r.open("C1").await;
    r.settle().await;
    r.send(Command::RunSlash {
        conversation: "C1".into(),
        thread: None,
        doc: doc("/lunch"),
    });
    r.settle().await;
    let token = r.s.command_calls.lock().unwrap()[0].client_token.clone();
    assert!(token.starts_with("web-"), "{token}");
    event(&r, opened(&ClientToken(token), dialog("V1", vec![]))).await;
    assert_eq!(top(&r).title, "Order lunch");
}

#[tokio::test(start_paused = true)]
async fn a_dialog_stays_in_its_workspace() {
    let one = start_app(true).await;
    let two = start_app(true).await;
    let token = press(&one).await;
    let view = || dialog("V1", vec![ViewBlock::Input(line("q", None))]);
    // Both hear of it when the user is in both.
    event(&two, opened(&token, view())).await;
    event(&one, opened(&token, view())).await;
    assert!(shown(&two).is_none());
    typed(&one, in_dialog("V1", "q"), "soup").await;
    typed(&two, in_dialog("V1", "q"), "pie").await;
    assert_eq!(field(&top(&one), 0).0, "soup");
    assert!(shown(&two).is_none());
}

#[tokio::test(start_paused = true)]
async fn signing_out_drops_the_dialog() {
    let r = start_form().await;
    r.send(Command::SignOut);
    r.settle().await;
    assert!(shown(&r).is_none());

    // The session ends while a submit is on its way.
    let r = start_form().await;
    typed(&r, in_dialog("V1", "q"), "soup").await;
    let answer = r.s.views.coming_submit();
    submit(&r).await;
    answer.send(Err(Error::InvalidAuth)).unwrap();
    r.settle().await;
    let v = r.core.view();
    assert_eq!(v.status, Status::SignedOut { by_user: false });
    assert!(v.dialog.is_none());
}

#[tokio::test(start_paused = true)]
async fn switched_off_dialogs_are_ignored() {
    let r = start_app(false).await;
    let e = opened(&ClientToken("web-1".into()), dialog("V1", vec![]));
    event(&r, ViewOpened { view: None, ..e }).await;
    r.event(updated(dialog("V1", vec![])));
    r.settle().await;
    r.send(Command::SubmitDialog { key: 1 });
    r.send(Command::CloseDialog { key: 1, all: true });
    r.settle().await;
    assert!(shown(&r).is_none());
    assert!(r.s.views.fetched.lock().unwrap().is_empty());
    assert!(r.s.views.closed.lock().unwrap().is_empty());
    assert_eq!((presses(&r), submits(&r)), (0, 0));
}

#[tokio::test(start_paused = true)]
async fn an_event_without_its_view_loads_it() {
    let view = || dialog("V1", vec![ViewBlock::Input(line("q", None))]);
    let bare = |token: &ClientToken| ViewOpened {
        view: None,
        ..opened(token, view())
    };
    let r = start_app(true).await;
    let answer = r.s.views.coming_get();
    let token = press(&r).await;
    event(&r, bare(&token)).await;
    assert_eq!(top(&r).phase, Phase::Loading);
    assert_eq!(*r.s.views.fetched.lock().unwrap(), ["V1"]);
    answer.send(Ok(view())).unwrap();
    r.settle().await;
    let d = top(&r);
    assert_eq!((&d.phase, d.rows.len()), (&Phase::Ready, 1));
    assert!(d.app.is_some());
    close(&r, false).await;

    let r = start_app(true).await;
    let token = press(&r).await;
    event(&r, bare(&token)).await;
    assert!(matches!(top(&r).phase, Phase::Failed(_)));
    assert!(!top(&r).submit_enabled);
    close(&r, false).await;
    assert!(shown(&r).is_none());
}

#[tokio::test(start_paused = true)]
async fn an_update_replaces_the_view_and_keeps_the_input() {
    let r = start_form().await;
    typed(&r, in_dialog("V1", "q"), "soup").await;
    let more = || {
        let fields = [line("q", None), line("r", None)];
        fields.map(ViewBlock::Input).to_vec()
    };
    r.event(updated(dialog("V1", more())));
    r.settle().await;
    assert_eq!(top(&r).rows.len(), 2);
    assert_eq!(field(&top(&r), 0).0, "soup");

    // Two updates to load: the answer to the first is old by then.
    let (first, second) = (r.s.views.coming_get(), r.s.views.coming_get());
    for _ in 0..2 {
        let Event::ViewUpdated(mut e) = updated(dialog("V1", vec![])) else {
            unreachable!()
        };
        e.view = None;
        r.event(Event::ViewUpdated(e));
        r.settle().await;
    }
    first.send(Ok(dialog("V1", vec![]))).unwrap();
    r.settle().await;
    let three = [line("q", None), line("r", None), line("s", None)];
    let newest: View = dialog("V1", three.map(ViewBlock::Input).to_vec());
    second.send(Ok(newest)).unwrap();
    r.settle().await;
    assert_eq!(top(&r).rows.len(), 3);
    assert_eq!(field(&top(&r), 0).0, "soup");
}

#[tokio::test(start_paused = true)]
async fn typed_text_goes_to_the_app_when_it_asked() {
    let on = |enter, character| Some(DispatchOn { enter, character });
    let r = start_dialog(vec![
        ViewBlock::Input(line("enter", on(true, false))),
        ViewBlock::Input(line("each", on(false, true))),
        ViewBlock::Input(line("both", on(true, true))),
        ViewBlock::Input(line("quiet", None)),
    ])
    .await;
    let before = presses(&r);
    let sent = |r: &Run| -> Vec<(String, String)> {
        let all = r.s.presses.lock().unwrap();
        let word = |v: &Value, k: &str| v[k].as_str().unwrap().to_string();
        all[before..]
            .iter()
            .map(|p| serde_json::from_str::<Value>(&p.action.0).unwrap())
            .map(|v| (word(&v, "block_id"), word(&v, "value")))
            .collect()
    };
    let rest = || tokio::time::sleep(Duration::from_secs(1));
    let one = |block: &str, text: &str| vec![(block.to_string(), text.to_string())];

    typed(&r, in_dialog("V1", "enter"), "soup").await;
    typed(&r, in_dialog("V1", "quiet"), "x").await;
    for quiet in ["quiet", "each"] {
        let id = in_dialog("V1", quiet);
        r.send(Command::EnterDialogText { id });
    }
    rest().await;
    assert!(sent(&r).is_empty());
    let id = in_dialog("V1", "enter");
    r.send(Command::EnterDialogText { id });
    rest().await;
    assert_eq!(sent(&r), one("enter", "soup"));
    let call = r.s.presses.lock().unwrap().last().unwrap().clone();
    assert_eq!(state_of(&call.state, "quiet")["value"], "x");
    assert!(matches!(call.container, slack_api::Container::View { view_id } if view_id == "V1"));

    for t in ["p", "pi", "pie"] {
        typed(&r, in_dialog("V1", "each"), t).await;
    }
    rest().await;
    assert_eq!(sent(&r)[1..], one("each", "pie"), "once typing rests");

    typed(&r, in_dialog("V1", "both"), "tea").await;
    let id = in_dialog("V1", "both");
    r.send(Command::EnterDialogText { id });
    rest().await;
    assert_eq!(sent(&r)[2..], one("both", "tea"), "Enter does not wait");

    // It may open a dialog too.
    let mut next = dialog("V2", vec![]);
    next.previous_id = Some("V1".into());
    event(&r, opened(&last_token(&r), next)).await;
    assert_eq!(top(&r).depth, 2);
}

#[tokio::test(start_paused = true)]
async fn a_button_in_a_dialog_is_pressed_once() {
    let form = || vec![ViewBlock::Input(line("q", None)), lone("b", "button")];
    let r = start_dialog(form()).await;
    let before = presses(&r);
    typed(&r, in_dialog("V1", "q"), "soup").await;
    uses(&r, 1, Choice::Press).await;
    assert!(control_at(&top(&r), 1).busy);
    uses(&r, 1, Choice::Press).await;
    assert_eq!(presses(&r), before + 1);
    // The rest of the form still works.
    typed(&r, in_dialog("V1", "q"), "soups").await;
    assert_eq!(field(&top(&r), 0).0, "soups");
    // The app's answer frees it.
    r.event(updated(dialog("V1", form())));
    r.settle().await;
    assert!(!control_at(&top(&r), 1).busy);

    *r.s.press_error.lock().unwrap() = Some("post_error");
    uses(&r, 1, Choice::Press).await;
    assert_eq!(toast(&r).as_deref(), Some("The app didn't respond"));
    assert!(!control_at(&top(&r), 1).busy);
    assert_eq!(field(&top(&r), 0).0, "soups");

    // An app that never answers frees it too.
    *r.s.press_error.lock().unwrap() = None;
    uses(&r, 1, Choice::Press).await;
    assert!(control_at(&top(&r), 1).busy);
    tokio::time::sleep(Duration::from_secs(6)).await;
    assert!(!control_at(&top(&r), 1).busy);
}

fn row(r: &Run, at: usize) -> MenuRow {
    let v = r.core.view();
    match &v.control_menu.as_ref().expect("an open menu").state {
        MenuState::Ready(groups) => groups[0].rows[at].clone(),
        s => panic!("no rows: {s:?}"),
    }
}

async fn search(r: &Run, at: usize, query: &str) {
    r.send(Command::SearchControlOptions {
        id: control_at(&top(r), at).id.unwrap(),
        query: query.into(),
    });
    tokio::time::sleep(Duration::from_millis(300)).await;
}

#[tokio::test(start_paused = true)]
async fn menus_in_a_dialog_choose_what_they_found() {
    let kinds = ["external_select", "users_select", "channels_select"];
    let blocks = kinds.map(|k| ViewBlock::Input(control(k, k)));
    let r = start_dialog(blocks.to_vec()).await;
    let before = presses(&r);

    search(&r, 0, "Bet").await;
    let beta = row(&r, 0);
    uses(&r, 0, beta.choice).await;
    assert!(r.core.view().control_menu.is_none(), "closed by the choice");
    assert_eq!(control_at(&top(&r), 0).selected.unwrap().texts, ["Beta"]);
    // The next search keeps the choice.
    search(&r, 0, "Al").await;
    assert_eq!(control_at(&top(&r), 0).selected.unwrap().texts, ["Beta"]);

    search(&r, 1, "Ann").await;
    let ann = row(&r, 0);
    uses(&r, 1, ann.choice).await;
    search(&r, 2, "gen").await;
    let general = row(&r, 0);
    uses(&r, 2, general.choice).await;

    submit(&r).await;
    assert_eq!(presses(&r), before, "only with the submit");
    let state = r.s.views.submitted.lock().unwrap()[0].state.clone();
    let of = |k: &str| state_of(&state, k);
    assert_eq!(
        of("external_select")["selected_option"]["text"]["text"],
        "Beta"
    );
    assert_eq!(of("users_select")["selected_user"], "U1");
    assert_eq!(of("channels_select")["selected_channel"], "C1");

    // The dialog changed under the menu.
    search(&r, 1, "Ann").await;
    assert!(r.core.view().control_menu.is_some());
    r.event(updated(dialog("V1", vec![])));
    r.settle().await;
    assert!(r.core.view().control_menu.is_none());
}

#[test]
fn nothing_of_a_dialog_reaches_the_cache_or_a_debug_print() {
    let dir = std::env::temp_dir().join(format!("slack-core-dialogs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = slack_store::Store::open(&dir.join("cache.db")).unwrap();
    // A runtime of its own: dropping it ends the core's tasks, which closes the store.
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .start_paused(true)
        .build()
        .unwrap();
    let (shared, token) = rt.block_on(async {
        let r = start_with(shared(true), store).await;
        r.open("C1").await;
        r.settle().await;
        let token = press(&r).await;
        let blocks = vec![ViewBlock::Input(line("q", None))];
        event(&r, opened(&token, dialog("VSECRET", blocks))).await;
        let text = Command::SetDialogText {
            id: in_dialog("VSECRET", "q"),
            text: "my secret".into(),
            count: 1,
        };
        let mut seen = format!("{text:?}");
        r.send(text);
        r.settle().await;
        submit(&r).await;
        seen += &format!("{:?}", top(&r));
        assert!(seen.contains("Submit") || seen.contains("Failed"), "{seen}");
        assert!(!seen.to_lowercase().contains("secret"), "{seen}");
        (r.s.clone(), token)
    });
    drop(rt);
    // Windows cannot read or remove the files of an open store.
    assert_eq!(Arc::strong_count(&shared), 1, "the store is still open");
    let files = std::fs::read_dir(&dir).unwrap();
    let disk: Vec<u8> = files
        .flat_map(|f| std::fs::read(f.unwrap().path()).unwrap())
        .collect();
    let has = |t: &str| disk.windows(t.len()).any(|w| w == t.as_bytes());
    assert!(has("Order"), "the message is cached");
    for t in ["VSECRET", "my secret", "Order lunch", token.0.as_str()] {
        assert!(!has(t), "{t}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The app never got the choice, so the same one can be sent again.
#[tokio::test(start_paused = true)]
async fn a_choice_that_did_not_go_out_can_be_made_again() {
    let r = start_dialog(vec![lone("who", "users_select")]).await;
    let before = presses(&r);
    let ann = || Choice::Users(vec!["U1".into()]);
    *r.s.press_error.lock().unwrap() = Some("post_error");
    uses(&r, 0, ann()).await;
    assert_eq!(presses(&r), before + 1);
    let c = control_at(&top(&r), 0);
    assert_eq!(c.selected.as_ref().unwrap().texts, ["Ann"]);
    assert!(c.sends(&ann()));

    *r.s.press_error.lock().unwrap() = None;
    uses(&r, 0, ann()).await;
    assert_eq!(presses(&r), before + 2);
    assert!(!control_at(&top(&r), 0).sends(&ann()));
    uses(&r, 0, ann()).await;
    assert_eq!(presses(&r), before + 2, "the app has it now");
}

/// The same for the picks of a multi menu, which go when it closes.
#[tokio::test(start_paused = true)]
async fn picks_that_did_not_go_out_can_be_made_again() {
    let r = start_dialog(vec![lone("who", "multi_users_select")]).await;
    let before = presses(&r);
    let toggle = async |times: usize| {
        search(&r, 0, "Ann").await;
        for _ in 0..times {
            let id = control_at(&top(&r), 0).id.unwrap();
            let key = row(&r, 0).key;
            r.send(Command::ToggleControlOption { id, key });
            r.settle().await;
        }
        let (send, confirmed) = (true, false);
        r.send(Command::CloseControlMenu { send, confirmed });
        r.settle().await;
    };
    *r.s.press_error.lock().unwrap() = Some("post_error");
    toggle(1).await;
    assert_eq!(presses(&r), before + 1);
    toggle(0).await;
    assert_eq!(presses(&r), before + 1, "only looked at");
    toggle(2).await;
    assert_eq!(presses(&r), before + 2);
}

#[tokio::test(start_paused = true)]
async fn a_preselected_person_is_looked_up() {
    let r = start_app(true).await;
    let token = press(&r).await;
    let who = json!({"type": "users_select", "action_id": "a", "initial_user": "U77"});
    let block = json!({"type": "actions", "block_id": "who", "elements": [who]});
    let m: Message = serde_json::from_value(json!({"ts": "1.1", "blocks": [block]})).unwrap();
    let blocks = vec![ViewBlock::Block(m.blocks.unwrap().remove(0))];
    r.event(Event::ViewOpened(Box::new(opened(
        &token,
        dialog("V1", blocks),
    ))));
    r.settle().await;
    let named = control_at(&top(&r), 0).selected.unwrap().texts;
    assert_eq!(named, ["u77"]);
}
