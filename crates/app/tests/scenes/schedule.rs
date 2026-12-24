//! The phase 7 T14a scenes: the send button's schedule menu and the custom time modal.

use super::{open_channel, type_text, wait};
use rune::{Key, KeyEvent, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{TopItem, ViewKind, ViewStatus};

/// The send menu open over a composer with text.
pub fn menu(rt: &mut Runtime<State>) {
    type_text(rt, "Thanks, I will send the build log tomorrow.");
    rt.click("composer-send-options");
    rt.frame(1.0 / 60.0);
}

/// The custom time modal with its time menu closed.
pub fn custom(rt: &mut Runtime<State>) {
    menu(rt);
    rt.click("schedule-custom");
    rt.frame(1.0 / 60.0);
}

/// Scheduling is off (#70), so nothing loads the count or adds the sidebar row: the scene
/// adds the row.
fn add_row(rt: &mut Runtime<State>, count: usize) {
    rt.state.edit_view(|v| {
        v.top_items.retain(|t| t.kind != ViewKind::Scheduled);
        v.top_items.push(TopItem {
            kind: ViewKind::Scheduled,
            title: "Scheduled".into(),
            bold: false,
            count: 0,
            plain: count,
        });
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
}

/// The Scheduled view with its sidebar row.
pub fn view(rt: &mut Runtime<State>) {
    add_row(rt, 2);
    rt.click("top-scheduled");
    wait(rt, "the scheduled view", |s| {
        s.view_state().view.as_ref().is_some_and(|d| {
            d.kind == ViewKind::Scheduled
                && d.state == ViewStatus::Ready
                && d.scheduled().is_some_and(|v| !v.rows.is_empty())
        })
    });
    add_row(rt, 2);
    for _ in 0..40 {
        rt.frame(0.05);
    }
}

/// The Scheduled view with the first row's text in the edit box, a word added.
pub fn edit(rt: &mut Runtime<State>) {
    view(rt);
    let id = rt
        .state
        .view_state()
        .view
        .as_ref()
        .unwrap()
        .scheduled()
        .unwrap()
        .rows[0]
        .id
        .clone();
    rt.click(&format!("scheduled-edit-{id}"));
    rt.frame(1.0 / 60.0);
    rt.key(KeyEvent {
        key: Key::End,
        mods: Mods::NONE,
    });
    type_text(rt, " Thanks!");
    for _ in 0..20 {
        rt.frame(0.05);
    }
}

/// #general with the note above its composer.
pub fn note(rt: &mut Runtime<State>) {
    wait(rt, "the scheduled count", |s| {
        s.view_state().scheduled_count > 0
    });
    open_channel(rt, "CDEMOGEN");
    wait(rt, "the note", |s| s.view_state().scheduled_in_channel > 0);
    for _ in 0..40 {
        rt.frame(0.05);
    }
}
