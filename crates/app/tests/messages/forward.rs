//! Forward, copy link and the quick reactions of the hover toolbar (phase 7 T12). Headless, on
//! demo data.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, ShareCommand};
use support::{count, demo_runtime_keys, has_key, has_text, hover, press, settle, type_text, wait};

const GENERAL: &str = "CDEMOGEN";

fn open_general() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click(GENERAL);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(GENERAL)
    });
    settle(&mut rt);
    rt
}

/// Up from the empty composer focuses the newest message.
fn focus_newest(rt: &mut Runtime<State>) -> String {
    rt.click("composer-input");
    // #general starts with a draft: clear it, Up is the caret's while it has text.
    press(rt, Key::Command('a'), Mods::CMD);
    press(rt, Key::Backspace, Mods::NONE);
    press(rt, Key::Up, Mods::SHIFT);
    settle(rt);
    rt.state
        .focused_message()
        .expect("a focused message")
        .to_string()
}

/// F on the newest message, the recents listed.
fn open_forward(rt: &mut Runtime<State>) -> String {
    let ts = focus_newest(rt);
    press(rt, Key::Text("f".into()), Mods::NONE);
    wait(rt, "the destinations", |s| {
        !s.view_state().forward_targets.is_empty()
    });
    ts
}

fn newest_ts(rt: &Runtime<State>) -> String {
    rt.state.view_state().messages.last().unwrap().ts.clone()
}

#[test]
fn f_opens_forward_for_focused_message() {
    let mut rt = open_general();
    assert!(!has_key(&rt, "forward-modal"));
    open_forward(&mut rt);
    assert!(has_key(&rt, "forward-modal"));
    assert!(has_text(&rt, "Forward this message"));
    assert_eq!(
        count(&rt, |c| matches!(c, Command::Share(ShareCommand::Open))),
        1
    );
    // Esc closes it.
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "forward-modal"));
}

#[test]
fn forward_modal_sends_forward() {
    let mut rt = open_general();
    let ts = open_forward(&mut rt);
    let target = rt.state.view_state().forward_targets[0].clone();
    rt.click(&format!("forward-target-{}", target.id));
    settle(&mut rt);
    assert!(has_key(&rt, "forward-chip"));
    type_text(&mut rt, "Worth a look");
    rt.click("forward-send");
    settle(&mut rt);
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| matches!(c, Command::Share(ShareCommand::Message { .. })))
            .collect::<Vec<_>>(),
        [&Command::Share(ShareCommand::Message {
            channel: GENERAL.into(),
            ts,
            to: target.id,
            note: "Worth a look".into(),
        })]
    );
    assert!(!has_key(&rt, "forward-modal"));
}

#[test]
fn forward_button_disabled_without_destination() {
    let mut rt = open_general();
    open_forward(&mut rt);
    rt.click("forward-send");
    settle(&mut rt);
    assert_eq!(
        count(&rt, |c| matches!(
            c,
            Command::Share(ShareCommand::Message { .. })
        )),
        0
    );
    assert!(has_key(&rt, "forward-modal"));
}

#[test]
fn quick_reaction_button_adds_reaction() {
    let mut rt = open_general();
    let ts = newest_ts(&rt);
    let first = rt.state.view_state().quick_reactions[0].name.clone();
    assert_eq!(rt.state.view_state().quick_reactions.len(), 3);
    hover(&mut rt, &ts);
    rt.click(&format!("quick-{ts}-{first}"));
    assert_eq!(
        rt.state
            .sent_commands()
            .iter()
            .filter(|c| matches!(c, Command::ToggleReaction { .. }))
            .collect::<Vec<_>>(),
        [&Command::ToggleReaction {
            channel: GENERAL.into(),
            ts,
            name: first,
        }]
    );
}

#[test]
fn copy_link_puts_link_on_clipboard() {
    let mut rt = open_general();
    let ts = newest_ts(&rt);
    let (url, root) = {
        let v = rt.state.view_state();
        (
            v.workspace_url.clone(),
            v.messages.last().unwrap().thread_ts.clone(),
        )
    };
    hover(&mut rt, &ts);
    rt.click(&format!("more-{ts}"));
    rt.click("menu-copy-link");
    let link = slack_core::permalink(&url, GENERAL, &ts, root.as_deref());
    assert!(link.contains("/archives/CDEMOGEN/p"), "{link}");
    assert_eq!(rt.take_copy_request().as_deref(), Some(link.as_str()));
    assert_eq!(
        count(
            &rt,
            |c| matches!(c, Command::ShowToast { text } if text == "Link copied")
        ),
        1
    );
}

#[test]
fn toast_shows_its_label() {
    let mut rt = open_general();
    rt.state.edit_view(|v| {
        v.toast = Some(slack_core::Toast {
            text: "Message forwarded".into(),
            undo: Some(Command::Refresh),
            label: "View".into(),
            seq: 7,
        })
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(has_text(&rt, "View"));
    assert!(!has_text(&rt, "Undo"));
}

/// The dropdown and the chip draw `#`, a lock or an avatar by the destination's kind.
#[test]
fn forward_targets_show_channel_glyphs() {
    use slack_core::JumpKind;
    let mut rt = open_general();
    open_forward(&mut rt);
    let targets: Vec<_> = rt
        .state
        .view_state()
        .forward_targets
        .iter()
        .take(5)
        .cloned()
        .collect();
    let mut kinds = std::collections::HashSet::new();
    for t in &targets {
        let (hash, lock) = (
            has_key(&rt, &format!("forward-hash-{}", t.id)),
            has_key(&rt, &format!("forward-lock-{}", t.id)),
        );
        assert_eq!(hash, t.kind == JumpKind::Channel, "{t:?}");
        assert_eq!(lock, t.kind == JumpKind::PrivateChannel, "{t:?}");
        kinds.insert(std::mem::discriminant(&t.kind));
    }
    assert!(kinds.len() > 1, "demo recents mix kinds: {targets:?}");
    // The chip keeps the mark.
    let pick = targets[0].clone();
    rt.click(&format!("forward-target-{}", pick.id));
    settle(&mut rt);
    let chip_mark = has_key(&rt, &format!("forward-hash-{}", pick.id))
        || has_key(&rt, &format!("forward-lock-{}", pick.id));
    assert_eq!(
        chip_mark,
        matches!(pick.kind, JumpKind::Channel | JumpKind::PrivateChannel)
    );
}
