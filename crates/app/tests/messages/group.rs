//! A group mention opens the group's dialog (T4). Headless, on demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Loadable, Span, TextStyle};
use std::sync::Arc;
use support::{count, demo_runtime_keys, has_key, has_text, press, settle, wait};

const HELP_DESK: &str = "CDEMOHLP";
// Not the demo's own mention, which would be a second link of the same id.
const DESIGN: &str = "SDEMODSN";

fn open_dialog() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(HELP_DESK);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(HELP_DESK)
    });
    settle(&mut rt);
    // The newest message gets the mention: the demo's own is scrolled out of sight.
    rt.state.edit_view(|v| {
        let m = v.messages.last_mut().expect("a message");
        Arc::make_mut(m).spans = vec![Span::GroupMention {
            id: DESIGN.into(),
            name: "design".into(),
            is_self: false,
            style: TextStyle::default(),
        }];
    });
    rt.invalidate();
    settle(&mut rt);
    rt.click(&slack_core::group_link(DESIGN));
    wait(&mut rt, "the members", |s| {
        let group = s.view_state().group.as_ref();
        group.is_some_and(|g| matches!(&g.members, Loadable::Ready(rows) if !rows.is_empty()))
    });
    settle(&mut rt);
    rt
}

fn closed(rt: &mut Runtime<State>) {
    wait(rt, "the dialog to close", |s| {
        s.view_state().group.is_none()
    });
    settle(rt);
    assert!(!has_key(rt, "group-dialog"));
}

fn first_member(rt: &Runtime<State>) -> String {
    let group = rt.state.view_state().group.clone().expect("a group");
    match group.members {
        Loadable::Ready(rows) => format!("member-{}", rows[0].user),
        other => panic!("members not ready: {other:?}"),
    }
}

#[test]
fn a_group_mention_opens_the_dialog_and_escape_closes_it() {
    let mut rt = open_dialog();
    assert!(has_key(&rt, "group-dialog"));
    assert!(has_text(&rt, "Design team") && has_text(&rt, "@design \u{b7} 3 members"));
    let row = first_member(&rt);
    assert!(has_key(&rt, &row));
    press(&mut rt, Key::Escape, Mods::NONE);
    closed(&mut rt);
}

#[test]
fn a_click_on_a_member_closes_the_dialog() {
    let mut rt = open_dialog();
    let row = first_member(&rt);
    rt.click(&row);
    assert_eq!(count(&rt, |c| matches!(c, Command::CloseGroup)), 1);
    closed(&mut rt);
}

#[test]
fn switching_workspace_closes_the_dialog() {
    let mut state = rusty_slack::ui::State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = support::launch(state, true);
    wait(&mut rt, "the channels", |s| {
        s.view_state().selected.is_some()
    });
    rt.state.send(Command::OpenGroup { id: DESIGN.into() });
    wait(&mut rt, "the dialog", |s| s.view_state().group.is_some());
    // As a notification click does: the dialog holds the rail keys.
    rt.state.notification_clicked_in("TDEMO2", "CNWLGEN", None);
    settle(&mut rt);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    press(&mut rt, Key::Command('1'), Mods::CMD);
    wait(&mut rt, "it to be closed", |s| {
        s.view_state().group.is_none()
    });
}
