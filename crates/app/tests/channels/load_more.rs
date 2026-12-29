//! A channel list shown in part has a "Load more" button.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::Browser;
use std::sync::Arc;
use support::folds::answered;
use support::{demo_runtime_keys, focused_key, has_key, info, press, settle, type_text, wait};

const MORE: &str = "browser-more";

/// The browser open on more channels than one load reads.
fn ready() -> Runtime<State> {
    support::own_process();
    // SAFETY: the process is this test's own, and this is before any thread starts.
    unsafe { std::env::set_var("RUSTY_SLACK_DEMO_CHANNELS", "3100") };
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let primary_shift = Mods {
        shift: true,
        ..support::primary()
    };
    press(&mut rt, Key::Command('l'), primary_shift);
    wait(&mut rt, "the browser", |s| {
        let b = s.view_state().browser.as_ref();
        b.is_some_and(|b| !b.loading && !b.rows.is_empty())
    });
    settle(&mut rt);
    rt
}

fn edit(rt: &mut Runtime<State>, change: impl FnOnce(&mut Browser)) {
    rt.state.edit_view(|v| {
        change(Arc::make_mut(v.browser.as_mut().expect("open")));
    });
    rt.invalidate();
    settle(rt);
}

fn label(rt: &Runtime<State>) -> String {
    info(rt, MORE).and_then(|e| e.label).expect("a button")
}

#[test]
fn load_more_reads_the_rest_and_the_notice_goes() {
    let mut rt = ready();
    assert_eq!(label(&rt), "Load more");
    rt.update(|_, tx| tx.focus(MORE, true));
    settle(&mut rt);
    rt.take_announcements();
    press(&mut rt, Key::Enter, Mods::NONE);
    // Taken as a wake-up takes it, which is where it is announced.
    answered(&mut rt, "the whole list", |s| {
        s.view_state().browser.as_ref().is_some_and(|b| !b.partial)
    });
    let said: Vec<String> = rt.take_announcements().into_iter().map(|a| a.0).collect();
    settle(&mut rt);
    assert!(!has_key(&rt, MORE) && !has_key(&rt, "browser-partial"));
    assert!(said.iter().any(|s| s.ends_with("channels")), "{said:?}");
    // The focus has somewhere to be, and typing goes on.
    assert_eq!(focused_key(&rt).as_deref(), Some("browser-input"));
    type_text(&mut rt, "p");
    wait(&mut rt, "typed into the field", |s| {
        let b = s.view_state().browser.as_ref();
        b.is_some_and(|b| b.query == "p")
    });
}

#[test]
fn the_last_page_leaves_the_focus_on_another_control() {
    let mut rt = ready();
    rt.update(|_, tx| tx.focus(MORE, true));
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    // Gone elsewhere before the answer is taken.
    rt.update(|_, tx| tx.focus("browser-create", true));
    rt.frame(0.0);
    answered(&mut rt, "the whole list", |s| {
        s.view_state().browser.as_ref().is_some_and(|b| !b.partial)
    });
    settle(&mut rt);
    assert!(!has_key(&rt, MORE));
    assert_eq!(focused_key(&rt).as_deref(), Some("browser-create"));
}

#[test]
fn the_button_waits_while_loading_and_offers_another_try_after_a_failure() {
    let mut rt = ready();
    rt.update(|_, tx| tx.focus(MORE, true));
    settle(&mut rt);
    edit(&mut rt, |b| b.loading_more = true);
    assert!(label(&rt).starts_with("Loading"), "{}", label(&rt));
    assert_eq!(focused_key(&rt).as_deref(), Some(MORE), "focus kept");
    let sent = rt.state.commands_sent();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(rt.state.commands_sent(), sent, "takes no press");
    let words = "Slack is busy. Try again in a minute.";
    edit(&mut rt, |b| {
        (b.loading_more, b.more_error) = (false, Some(words.into()));
    });
    assert_eq!(label(&rt), "Try again");
    assert_eq!(focused_key(&rt).as_deref(), Some(MORE), "focus kept");
    assert!(rt.accessibility_json().to_string().contains(words));
}
