//! "Clean up your channel list": pick channels, confirm, and only then are they left.
//! Headless, on the demo workspace.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{CleanupAction, CleanupCommand, Command};
use support::{
    demo_runtime_keys, focused_key, has_key, has_text, info, press, settle, wait, wait_synced,
};

/// Stale, private, and the oldest without a mark.
const KICKOFF: &str = "cleanup-row-CDEMOOLD2";

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

fn open() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    click(&mut rt, "sidebar-manage");
    click(&mut rt, "manage-cleanup");
    wait(&mut rt, "the channels", |s| {
        s.view_state().cleanup.is_some()
    });
    settle(&mut rt);
    rt
}

/// What was sent besides opening and closing the dialog.
fn applied(rt: &Runtime<State>) -> Vec<Command> {
    let sent = rt.state.sent_commands().to_vec();
    let apply = |c: &Command| matches!(c, Command::Cleanup(CleanupCommand::Apply { .. }));
    sent.into_iter().filter(apply).collect()
}

#[test]
fn nothing_is_picked_and_only_a_confirm_leaves() {
    let mut rt = open();
    assert!(has_text(&rt, "0 selected"));
    assert!(info(&rt, "cleanup-leave").unwrap().disabled);
    click(&mut rt, KICKOFF);
    click(&mut rt, "cleanup-leave");
    assert!(has_text(&rt, "Leave 1 channel?"));
    assert!(has_text(&rt, "Private: #project-kickoff"));
    click(&mut rt, "cleanup-confirm-cancel");
    assert!(has_text(&rt, "1 selected"), "the picks are kept");
    assert_eq!(applied(&rt), []);
    click(&mut rt, "cleanup-leave");
    click(&mut rt, "cleanup-ok");
    let team = rt.state.view_state().team_id.clone();
    assert_eq!(
        applied(&rt),
        [Command::Cleanup(CleanupCommand::Apply {
            team,
            action: CleanupAction::Leave,
            channels: vec!["CDEMOOLD2".into()],
        })]
    );
    assert!(!has_key(&rt, "cleanup"));
    wait(&mut rt, "the channel left", |s| {
        let mut rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
        !rows.any(|r| r.id == "CDEMOOLD2")
    });
}

/// Tabs until the focused key starts with `prefix`.
fn tab_to(rt: &mut Runtime<State>, prefix: &str) {
    for _ in 0..30 {
        if focused_key(rt).is_some_and(|k| k.starts_with(prefix)) {
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    panic!("Tab never reached {prefix}");
}

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

#[test]
fn keys_reach_every_control_and_escape_backs_out() {
    let mut rt = open();
    assert_eq!(focused_key(&rt).as_deref(), Some("cleanup-age"));
    key(&mut rt, Key::Enter);
    assert!(has_key(&rt, "cleanup-age-0"), "the picker opens");
    key(&mut rt, Key::Escape);
    assert_eq!(focused_key(&rt).as_deref(), Some("cleanup-age"));
    tab_to(&mut rt, "cleanup-row-");
    key(&mut rt, Key::Text(" ".into()));
    assert!(has_text(&rt, "1 selected"));
    tab_to(&mut rt, "cleanup-leave");
    tab_to(&mut rt, "cleanup-mute");
    key(&mut rt, Key::Enter);
    assert_eq!(focused_key(&rt).as_deref(), Some("cleanup-ok"));
    tab_to(&mut rt, "cleanup-confirm-cancel");
    key(&mut rt, Key::Escape);
    assert_eq!(focused_key(&rt).as_deref(), Some("cleanup-mute"));
    assert!(has_text(&rt, "1 selected"), "the picks are kept");
    key(&mut rt, Key::Escape);
    assert!(!has_key(&rt, "cleanup"));
    assert_eq!(applied(&rt), []);
}
