//! The dialog an app opens, headless on the demo: typing, submit, close and the focus.

use crate::support;

use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::dialogs::view_data::{DialogRow, DialogView, InputField, Phase};
use slack_core::interact::ControlKey;
use slack_core::{Command, demo_dialog_submits};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::dialog::{dialog, field, open, open_on, publish, runtime, wake};
use support::{count, demo_state, focused_key, has_key, info, press, settle, type_text};

/// Whether core has `text` in a text field of the dialog.
fn has_value(s: &State, text: &str) -> bool {
    let rows = dialog(s).into_iter().flat_map(|d| &d.rows);
    rows.into_iter().any(|r| {
        matches!(r, DialogRow::Input(i)
            if matches!(&i.field, InputField::Text(f) if f.value == text))
    })
}

fn texts(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::SetDialogText { .. }))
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
    publish(&mut rt, |d| {
        d.phase = Phase::Ready;
        d.answered += 1;
    });
    assert_eq!(texts(&rt), sent + 1);
}

#[test]
fn a_refused_submit_focuses_the_first_field_with_an_error() {
    let mut rt = open_on(demo_state(), "dialog-form");
    // The room the app says is taken, from the box's menu.
    let room = field(&rt, "room");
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
    // Core is past the submit before the UI first looks: the demo has it.
    let deadline = Instant::now() + Duration::from_secs(20);
    while demo_dialog_submits("dialog-submitting") == 0 {
        assert!(Instant::now() < deadline, "the demo never got the submit");
        std::thread::sleep(Duration::from_millis(10));
    }
    wake(&mut rt, "the submit", |s| {
        dialog(s).is_some_and(|d| d.phase == Phase::Submitting)
    });
    assert_ne!(focused_key(&rt), Some(field(&rt, "title")));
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
    wake(&mut rt, "the echo", |s| has_value(s, "Quarterly planning!"));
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

/// The focus a dialog asks for while its workspace is hidden is placed at the switch, not at
/// the next view: by then the user may be in another field.
#[test]
fn a_dialog_opened_while_hidden_takes_the_focus_at_the_switch() {
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = runtime(state);
    wake(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    let (teams, first) = rt.state.workspace_teams();
    // The press, and away before the dialog is there.
    rt.state.open_channel("dialog-form");
    rt.state
        .notification_clicked_in(&teams[1 - first], "none", None);
    // Visits until the dialog is there: a slow machine takes longer than any fixed wait.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        wake(&mut rt, "the dialog, hidden", |_| true);
        assert!(dialog(&rt.state).is_none());
        press(&mut rt, Key::Tab, Mods::CTRL);
        if dialog(&rt.state).is_some_and(|d| d.phase == Phase::Ready) {
            break;
        }
        assert!(Instant::now() < deadline, "the dialog came while hidden");
        press(&mut rt, Key::Tab, Mods::CTRL);
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(focused_key(&rt), Some(field(&rt, "title")));
    let other = field(&rt, "notes");
    rt.update(|_, tx| tx.focus(other.clone(), true));
    settle(&mut rt);
    wake(&mut rt, "the next view", |_| true);
    assert_eq!(focused_key(&rt), Some(other));
}

/// The long form: no other test submits it.
#[test]
fn a_second_submit_before_the_answer_sends_one() {
    let mut rt = open_on(demo_state(), "dialog-long");
    rt.click("app-dialog-submit");
    // Core's answer to the first is not in yet. From the long text too, Cmd+Return submits.
    let text = field(&rt, "question-0");
    rt.update(|_, tx| tx.focus(text, true));
    support::settle_frames(&mut rt);
    press(&mut rt, Key::Enter, Mods::CMD);
    assert_eq!(count(&rt, |c| matches!(c, Command::SubmitDialog { .. })), 2);
    wake(&mut rt, "the dialog gone", |s| dialog(s).is_none());
    assert_eq!(demo_dialog_submits("dialog-long"), 1);
    assert_eq!(rt.state.dialog_field("question-0"), None);
}

/// Core answered before the UI saw the submit: what was typed meanwhile still goes again.
#[test]
fn a_text_typed_before_a_fast_answer_goes_again() {
    let mut rt = open_on(demo_state(), "dialog-form");
    type_text(&mut rt, "!");
    let sent = texts(&rt);
    publish(&mut rt, |d| d.answered += 1);
    assert_eq!(texts(&rt), sent + 1);
}

/// What a submit asks of the focus is used up by its own outcome: not by an error that was
/// there before, and not left for a later update of the app.
#[test]
fn only_the_outcome_of_a_submit_moves_the_focus() {
    let mut rt = open_on(demo_state(), "dialog-errors");
    // The demo sends it as it opens.
    wake(&mut rt, "the errors", |s| {
        dialog(s).is_some_and(|d| d.first_error.is_some() && d.phase == Phase::Ready)
    });
    let (title, room) = (field(&rt, "title"), field(&rt, "room"));
    let submit_from_title = |rt: &mut Runtime<State>| {
        let to = field(rt, "title");
        rt.update(|_, tx| tx.focus(to, true));
        settle(rt);
        press(rt, Key::Enter, Mods::CMD);
    };
    // As a wake-up that takes this view.
    let lands = |rt: &mut Runtime<State>, change: fn(&mut DialogView)| {
        let before = rt.state.view_state().clone();
        let mut next = before.clone();
        change(Arc::make_mut(next.dialog.as_mut().expect("a dialog")));
        rt.update(|s, tx| {
            s.publish_view(Arc::new(next));
            s.dialog_moved_from(&before, tx);
        });
        settle(rt);
    };
    submit_from_title(&mut rt);
    lands(&mut rt, |_| {});
    assert_eq!(focused_key(&rt), Some(title.clone()));
    lands(&mut rt, |d| d.answered += 1);
    assert_eq!(focused_key(&rt), Some(room));

    submit_from_title(&mut rt);
    lands(&mut rt, |d| {
        d.answered += 1;
        d.first_error = None;
        d.phase = Phase::Failed("No answer.".into());
    });
    lands(&mut rt, |d| d.rev += 1);
    assert_eq!(focused_key(&rt), Some(title));
}

/// Also with every field off.
#[test]
fn escape_in_a_field_closes_on_the_first_press_during_a_submit() {
    let mut rt = open_on(demo_state(), "dialog-form");
    publish(&mut rt, |d| {
        d.phase = Phase::Submitting;
        for row in &mut d.rows {
            if let DialogRow::Input(input) = row
                && let InputField::Text(f) = &mut input.field
            {
                f.enabled = false;
            }
        }
    });
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(count(&rt, |c| matches!(c, Command::CloseDialog { .. })), 1);
}

/// The error comes into view with its field, also in the smallest window.
#[test]
fn a_refused_submit_shows_the_error_line() {
    refused_on_the_day(false);
}

/// The app replaces the form and refuses it in one go: the error still wins.
#[test]
fn a_replaced_and_refused_form_focuses_and_shows_the_error() {
    refused_on_the_day(true);
}

/// A new step that arrives already refused: its error wins over the scroll to the top.
#[test]
fn a_new_refused_step_shows_the_error() {
    refused_on_the_day_of(true, true);
}

/// Submits the form in the smallest window and refuses its day.
fn refused_on_the_day(replaced: bool) {
    refused_on_the_day_of(replaced, false);
}

/// `step`: the answer is the next step, with blocks of its own.
fn refused_on_the_day_of(replaced: bool, step: bool) {
    let size = (732.0, 540.0);
    let mut rt = Runtime::new(demo_state(), ui::view, size, Env::new(true, 1.0));
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    wake(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    // The day is the last but one field: out of sight here.
    open(&mut rt, "dialog-form");
    let mut day = field(&rt, "day");
    if step {
        day = day.replace("-day-day", "-next-day-day");
    }
    rt.click("app-dialog-submit");
    let before = rt.state.view_state().clone();
    let mut next = before.clone();
    let d = Arc::make_mut(next.dialog.as_mut().expect("a dialog"));
    d.answered += 1;
    d.rev += u64::from(replaced);
    d.step += u64::from(step);
    for row in &mut d.rows {
        if step && let DialogRow::Input(input) = row {
            let id = match &mut input.field {
                InputField::Text(f) => Some(&mut f.id),
                InputField::Control(c) => c.id.as_mut(),
                _ => None,
            };
            if let Some(ControlKey::Block { block, .. }) = id.map(|id| &mut id.key) {
                *block = format!("next-{block}");
            }
        }
        if let DialogRow::Input(input) = row
            && let InputField::Control(c) = &input.field
            && let Some(id) = &c.id
            && matches!(&id.key, ControlKey::Block { block, .. } if block.ends_with("day"))
        {
            d.first_error = Some(id.clone());
            input.error = Some("Pick another day.".into());
        }
    }
    let body = format!("app-dialog-body-{}", d.key);
    rt.update(|s, tx| {
        s.publish_view(Arc::new(next));
        s.dialog_moved_from(&before, tx);
    });
    settle(&mut rt);
    let rect = |key: &str| info(&rt, key).expect("shown").rect;
    let (body, error) = (rect(&body), rect(&format!("{day}-error")));
    assert!(
        error[1] >= body[1] && error[1] + error[3] <= body[1] + body[3],
        "{error:?} is outside {body:?}"
    );
    assert_eq!(focused_key(&rt), Some(day));
}
