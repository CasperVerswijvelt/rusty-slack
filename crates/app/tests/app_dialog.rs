//! The dialog an app opens, headless on the demo: typing, submit, close and the focus.

mod support;

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::dialogs::view_data::{DialogRow, DialogView, InputField, Phase};
use slack_core::{Command, demo_dialog_submits};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::{count, demo_state, focused_key, has_key, info, press, settle, type_text};

fn runtime(state: State) -> Runtime<State> {
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    rt
}

/// As the app's wake-up does, until `done`.
fn wake(rt: &mut Runtime<State>, what: &str, done: impl Fn(&State) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        rt.update(|s, tx| s.wake_refresh(tx, false));
        if done(&rt.state) {
            break;
        }
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
    settle(rt);
}

fn dialog(s: &State) -> Option<&DialogView> {
    s.view_state().dialog.as_deref()
}

/// A runtime on `state` with demo dialog `id` open, its app known.
fn open_on(state: State, id: &str) -> Runtime<State> {
    let mut rt = runtime(state);
    wake(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    open(&mut rt, id);
    rt
}

fn open(rt: &mut Runtime<State>, id: &str) {
    rt.state.open_channel(id);
    wake(rt, "the dialog", |s| {
        dialog(s).is_some_and(|d| d.phase == Phase::Ready && d.app.is_some())
    });
}

/// Whether core has `text` in a text field of the dialog.
fn has_value(s: &State, text: &str) -> bool {
    let rows = dialog(s).into_iter().flat_map(|d| &d.rows);
    rows.into_iter().any(|r| {
        matches!(r, DialogRow::Input(i)
            if matches!(&i.field, InputField::Text(f) if f.value == text))
    })
}

/// The element key of the field or control of block `block`.
fn field(rt: &Runtime<State>, block: &str) -> String {
    let key = dialog(&rt.state).expect("a dialog").key;
    format!("app-dialog-{key}-{block}-{block}")
}

fn texts(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::SetDialogText { .. }))
}

/// Publishes the view with its dialog changed.
fn publish(rt: &mut Runtime<State>, change: impl FnOnce(&mut DialogView)) {
    let mut v = rt.state.view_state().clone();
    change(Arc::make_mut(v.dialog.as_mut().expect("a dialog")));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

#[test]
fn typed_text_and_the_caret_stay_under_a_view_that_lands_meanwhile() {
    let mut rt = open_on(demo_state(), "dialog-form");
    assert_eq!(focused_key(&rt), Some(field(&rt, "title")));
    let before = rt.state.view_state().clone();
    press(&mut rt, Key::Left, Mods::NONE);
    type_text(&mut rt, "a");
    type_text(&mut rt, "b");
    press(&mut rt, Key::Backspace, Mods::NONE);
    let typed = Some(("Quarterly planninag", 18));
    assert_eq!(rt.state.dialog_field("title"), typed);
    assert_eq!(texts(&rt), 3);

    // Core has not seen any of it yet.
    rt.state.publish_view(Arc::new(before));
    rt.invalidate();
    settle(&mut rt);
    assert_eq!(rt.state.dialog_field("title"), typed);
    // Core has it all.
    wake(&mut rt, "the echo", |s| has_value(s, "Quarterly planninag"));
    assert_eq!(rt.state.dialog_field("title"), typed);

    // What core had no time to take before a submit goes again afterwards.
    type_text(&mut rt, "c");
    let sent = texts(&rt);
    publish(&mut rt, |d| d.phase = Phase::Submitting);
    assert_eq!(texts(&rt), sent);
    publish(&mut rt, |d| d.phase = Phase::Ready);
    assert_eq!(texts(&rt), sent + 1);
}

#[test]
fn a_refused_submit_focuses_the_first_field_with_an_error() {
    let mut rt = open_on(demo_state(), "dialog-form");
    // The room the app says is taken, from the box's menu.
    let room = field(&rt, "room");
    eprintln!(
        "DBG {:?} {room} {}",
        focused_key(&rt),
        dialog(&rt.state).unwrap().key
    );
    rt.click(&room);
    settle(&mut rt);
    rt.click(&format!("{room}-option-0"));
    wake(&mut rt, "the room", |_| true);
    rt.click("app-dialog-submit");
    wake(&mut rt, "the refusal", |s| {
        dialog(s).is_some_and(|d| d.first_error.is_some() && d.phase == Phase::Ready)
    });
    assert_eq!(focused_key(&rt), Some(room.clone()));
    assert!(has_key(&rt, &format!("{room}-error")));
}

/// The demo sends this one as it opens and never answers.
#[test]
fn a_dialog_met_mid_submit_takes_no_focus() {
    let mut rt = runtime(demo_state());
    wake(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    rt.state.open_channel("dialog-submitting");
    // Core is past the submit before the UI first looks.
    std::thread::sleep(Duration::from_millis(500));
    wake(&mut rt, "the submit", |s| {
        dialog(s).is_some_and(|d| d.phase == Phase::Submitting)
    });
    assert_ne!(focused_key(&rt), Some(field(&rt, "room")));
}

#[test]
fn closing_gives_the_focus_back() {
    let mut rt = runtime(demo_state());
    wake(&mut rt, "the composer", |s| {
        s.view_state().selected.is_some()
    });
    let composer = focused_key(&rt).expect("a focused composer");
    open(&mut rt, "dialog-form");
    assert_ne!(focused_key(&rt).as_ref(), Some(&composer));
    // A press beside the dialog does not close it.
    let scrim = info(&rt, "app-dialog-scrim").expect("the scrim").rect;
    rt.pointer_down(scrim[0] + 20.0, scrim[1] + 200.0);
    rt.pointer_up(scrim[0] + 20.0, scrim[1] + 200.0);
    wake(&mut rt, "a moment", |_| true);
    assert!(dialog(&rt.state).is_some());
    press(&mut rt, Key::Escape, Mods::NONE);
    wake(&mut rt, "the dialog gone", |s| dialog(s).is_none());
    assert_eq!(focused_key(&rt), Some(composer));
}

#[test]
fn a_workspace_switch_and_back_keeps_the_text() {
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = open_on(state, "dialog-form");
    type_text(&mut rt, "!");
    wake(&mut rt, "the echo", |_| true);
    let (teams, first) = rt.state.workspace_teams();
    let channel = rt.state.view_state().selected.clone().unwrap();
    rt.state
        .notification_clicked_in(&teams[1 - first], "none", None);
    wake(&mut rt, "the other workspace", |s| dialog(s).is_none());
    assert!(!has_key(&rt, "app-dialog"));
    rt.state
        .notification_clicked_in(&teams[first], &channel, None);
    wake(&mut rt, "the way back", |s| dialog(s).is_some());
    assert!(has_key(&rt, "app-dialog"));
    let text = rt.state.dialog_field("title").map(|f| f.0);
    assert_eq!(text, Some("Quarterly planning!"));
}

/// The long form: no other test submits it.
#[test]
fn a_second_submit_before_the_answer_sends_one() {
    let mut rt = open_on(demo_state(), "dialog-long");
    rt.click("app-dialog-submit");
    // Core's answer to the first is not in yet. From the long text too, Cmd+Return submits.
    let text = field(&rt, "question-0");
    rt.update(|_, tx| tx.focus(text, true));
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::CMD);
    assert_eq!(count(&rt, |c| matches!(c, Command::SubmitDialog { .. })), 2);
    wake(&mut rt, "the dialog gone", |s| dialog(s).is_none());
    assert_eq!(demo_dialog_submits("dialog-long"), 1);
    assert_eq!(rt.state.dialog_field("question-0"), None);
}
