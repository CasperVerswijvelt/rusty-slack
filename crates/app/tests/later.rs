//! Later, Files and the rail's More menu (phase 5 T11): saving and reminding from the keys, the
//! toolbar and the Later list; the Files view and the More menu. Headless, on the demo workspace.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, ViewKind, ViewStatus};
use support::{channel, demo_runtime_keys, has_key, hover, info, press, settle, type_text, wait};

const CTRL: Mods = Mods {
    ctrl: true,
    ..Mods::NONE
};

/// The newest message focused (Up in the empty composer), with its saved state set to `saved`.
fn focused(saved: bool) -> (Runtime<State>, String) {
    let mut rt = demo_runtime_keys();
    rt.state.edit_view(|v| {
        let n = v.messages.len();
        std::sync::Arc::make_mut(&mut v.messages[n - 1]).saved = saved;
    });
    rt.invalidate();
    settle(&mut rt);
    press(&mut rt, Key::Up, Mods::NONE);
    let ts = rt.state.focused_message().expect("focused").to_string();
    rt.state.record_commands();
    (rt, ts)
}

fn later_loaded(s: &State) -> bool {
    s.view_state().side.as_ref().is_some_and(|d| {
        d.kind == ViewKind::Later
            && d.state == ViewStatus::Ready
            && d.later().is_some_and(|l| !l.is_empty())
    })
}

fn files_loaded(s: &State) -> bool {
    s.view_state().view.as_ref().is_some_and(|d| {
        d.kind == ViewKind::Files
            && d.state == ViewStatus::Ready
            && d.files().is_some_and(|f| !f.is_empty())
    })
}

fn open_later() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click("rail-tile-Later");
    wait(&mut rt, "later", later_loaded);
    rt.state.record_commands();
    rt
}

fn open_files() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.click("rail-tile-More");
    settle(&mut rt);
    rt.click("more-files");
    wait(&mut rt, "files", files_loaded);
    rt.state.record_commands();
    rt
}

#[test]
fn a_saves_focused_message() {
    let (mut rt, ts) = focused(false);
    press(&mut rt, Key::Text("a".into()), Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::SaveMessage {
            channel: channel(&rt),
            ts,
        }]
    );
}

#[test]
fn a_on_saved_message_unsaves() {
    let (mut rt, ts) = focused(true);
    press(&mut rt, Key::Text("a".into()), Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::UnsaveMessage {
            channel: channel(&rt),
            ts,
        }]
    );
}

#[test]
fn m_opens_remind_menu_and_sets_due() {
    let (mut rt, ts) = focused(false);
    press(&mut rt, Key::Text("m".into()), Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "remind-menu"));
    for i in 0..5 {
        assert!(has_key(&rt, &format!("remind-option-{i}")), "option {i}");
    }
    rt.click("remind-option-1");
    let sent: Vec<Command> = rt.state.sent_commands().to_vec();
    let [
        Command::SetDue {
            channel: c,
            ts: t,
            due: Some(due),
        },
    ] = sent.as_slice()
    else {
        panic!("one SetDue with a time, got {sent:?}");
    };
    assert_eq!(
        (c.as_str(), t.as_str()),
        (channel(&rt).as_str(), ts.as_str())
    );
    // "In 1 hour".
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!((due - now - 3600).abs() < 30, "due {due} now {now}");
    settle(&mut rt);
    assert!(!has_key(&rt, "remind-menu"));
}

#[test]
fn toolbar_save_button_toggles() {
    let (mut rt, ts) = focused(false);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    hover(&mut rt, &ts);
    rt.click(&format!("save-{ts}"));
    let ch = channel(&rt);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::SaveMessage {
            channel: ch.clone(),
            ts: ts.clone(),
        }]
    );
    // Core says it is saved now: the same button removes it.
    rt.state.record_commands();
    rt.state.edit_view(|v| {
        let n = v.messages.len();
        std::sync::Arc::make_mut(&mut v.messages[n - 1]).saved = true;
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(has_key(&rt, &format!("saved-label-{ts}")));
    hover(&mut rt, &ts);
    rt.click(&format!("save-{ts}"));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::UnsaveMessage { channel: ch, ts }]
    );
}

#[test]
fn later_item_complete() {
    let mut rt = open_later();
    let item = rt
        .state
        .view_state()
        .side
        .as_ref()
        .unwrap()
        .later()
        .unwrap()[0]
        .clone();
    let key = format!("later-item-{}-{}", item.channel, item.ts);
    hover(&mut rt, &key);
    rt.click(&format!("later-complete-{}-{}", item.channel, item.ts));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::CompleteSaved {
            channel: item.channel,
            ts: item.ts,
        }]
    );
}

#[test]
fn later_item_opens_message() {
    let mut rt = open_later();
    let item = rt
        .state
        .view_state()
        .side
        .as_ref()
        .unwrap()
        .later()
        .unwrap()[0]
        .clone();
    rt.click(&format!("later-item-{}-{}", item.channel, item.ts));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenSavedItem {
            channel: item.channel,
            ts: item.ts,
        }]
    );
}

#[test]
fn files_click_downloads() {
    let mut rt = open_files();
    assert!(has_key(&rt, "view-header"));
    rt.state.edit_view(|v| v.can_download = true);
    rt.invalidate();
    settle(&mut rt);
    let f = rt
        .state
        .view_state()
        .view
        .as_ref()
        .unwrap()
        .files()
        .unwrap()[0]
        .clone();
    rt.click(&format!("file-row-{}", f.id));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::DownloadViewFile { id: f.id }]
    );
}

#[test]
fn ctrl_0_opens_more_menu() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Text("0".into()), CTRL);
    settle(&mut rt);
    assert!(has_key(&rt, "rail-more-menu"));
    for k in ["more-unreads", "more-threads", "more-browse", "more-files"] {
        assert!(has_key(&rt, k), "{k}");
    }
    // Browse channels waits for its view.
    assert!(info(&rt, "more-browse").unwrap().disabled);
    assert!(!info(&rt, "more-files").unwrap().disabled);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "rail-more-menu"));
    // Typing 0 into the composer is not the shortcut.
    type_text(&mut rt, "0");
    assert!(!has_key(&rt, "rail-more-menu"));
}

#[test]
fn more_menu_files_opens_files() {
    let mut rt = demo_runtime_keys();
    rt.click("rail-tile-More");
    settle(&mut rt);
    assert!(has_key(&rt, "rail-more-menu"));
    rt.state.record_commands();
    rt.click("more-files");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenView(ViewKind::Files)]
    );
    wait(&mut rt, "files", files_loaded);
    assert!(has_key(&rt, "view-header"));
    assert!(!has_key(&rt, "rail-more-menu"));
}

#[test]
fn top_row_later_opens_side_list() {
    let mut rt = demo_runtime_keys();
    assert!(!info(&rt, "top-later").expect("row").disabled);
    rt.state.record_commands();
    rt.click("top-later");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenView(ViewKind::Later)]
    );
    wait(&mut rt, "later", later_loaded);
    assert!(has_key(&rt, "side-later"));
    assert!(has_key(&rt, "composer"), "the pane keeps the conversation");
}
