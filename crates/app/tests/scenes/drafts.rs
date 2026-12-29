//! Scenes of "Drafts & sent".

use super::*;
use support::wait;

pub fn list(rt: &mut Runtime<State>) {
    rt.click("top-drafts");
    wait(rt, "the drafts", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.drafts().len() >= 3)
    });
}

/// The pointer on the first row: its actions show.
fn hover_first(rt: &mut Runtime<State>) {
    list(rt);
    let view = rt.state.view_state().view.as_ref().expect("a view");
    let key = format!("draft-open-{}", view.drafts()[0].key);
    support::hover(rt, &key);
}

pub fn hover(rt: &mut Runtime<State>) {
    hover_first(rt);
}

pub fn delete(rt: &mut Runtime<State>) {
    hover_first(rt);
    for _ in 0..10 {
        rt.frame(0.05);
    }
    let view = rt.state.view_state().view.as_ref().expect("a view");
    let key = format!("draft-delete-{}", view.drafts()[0].key);
    rt.click(&key);
}

pub fn sent(rt: &mut Runtime<State>) {
    rt.click("top-drafts");
    wait(rt, "the view", |s| s.view_state().view.is_some());
    rt.click("drafts-tab-sent");
    wait(rt, "the sent messages", |s| {
        let view = s.view_state().view.as_ref();
        view.and_then(|d| d.sent())
            .is_some_and(|l| !l.rows.is_empty())
    });
}

/// A DM with two saved drafts: the button over its box.
pub fn saved(rt: &mut Runtime<State>) {
    rt.state.open_channel("DDEMO4");
    wait(rt, "the saved drafts", |s| {
        s.view_state().selected.as_deref() == Some("DDEMO4")
            && s.view_state().saved_drafts.contains_key("DDEMO4")
    });
    support::settle(rt);
}

pub fn saved_menu(rt: &mut Runtime<State>) {
    saved(rt);
    rt.click("composer-saved-drafts");
}
