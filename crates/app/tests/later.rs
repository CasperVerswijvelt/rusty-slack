//! Later, Files and the rail's More menu (phase 5 T11): saving and reminding from the keys, the
//! toolbar and the Later list; the Files view and the More menu. Headless, on the demo workspace.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, DownloadState, FilesCommand, LaterTab, ViewKind, ViewStatus};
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
    press(&mut rt, Key::Up, Mods::SHIFT);
    let ts = rt.state.focused_message().expect("focused").to_string();
    rt.state.record_commands();
    (rt, ts)
}

fn later_loaded(s: &State) -> bool {
    s.view_state().side.as_ref().is_some_and(|d| {
        d.kind == ViewKind::Later(LaterTab::InProgress)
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
    rt.click("rail-tile-Files");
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
        [Command::Files(FilesCommand::DownloadViewFile { id: f.id })]
    );
}

#[test]
fn files_done_offers_open_and_reveal() {
    let mut rt = open_files();
    rt.state.edit_view(|v| v.can_download = true);
    let id = rt
        .state
        .view_state()
        .view
        .as_ref()
        .unwrap()
        .files()
        .unwrap()[0]
        .id
        .clone();
    rt.state
        .edit_view(|v| _ = v.downloads.insert(id.clone(), DownloadState::Done));
    rt.invalidate();
    settle(&mut rt);
    // Both are in the row's menu; the download button opens too.
    let row = format!("file-row-{id}");
    for item in ["row-action-reveal", "row-action-open"] {
        hover(&mut rt, &row);
        rt.click(&format!("{row}-more"));
        settle(&mut rt);
        rt.click(item);
        settle(&mut rt);
    }
    assert_eq!(
        rt.state.sent_commands(),
        [
            Command::Files(FilesCommand::OpenDownload {
                file_id: id.clone(),
                reveal: true
            }),
            Command::Files(FilesCommand::OpenDownload {
                file_id: id,
                reveal: false
            }),
        ]
    );
}

#[test]
fn the_more_key_opens_the_more_menu() {
    let mut rt = demo_runtime_keys();
    // Ctrl+0 on macOS, Alt+0 elsewhere.
    let mods = if cfg!(target_os = "macos") {
        CTRL
    } else {
        Mods::ALT
    };
    press(&mut rt, Key::Text("0".into()), mods);
    settle(&mut rt);
    assert!(has_key(&rt, "rail-more-menu"));
    for k in ["more-unreads", "more-threads", "more-browse"] {
        assert!(has_key(&rt, k), "{k}");
    }
    // Files is a rail tab: the menu holds only what the rail does not show.
    assert!(!has_key(&rt, "more-files"));
    assert!(!info(&rt, "more-browse").unwrap().disabled);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "rail-more-menu"));
    // Typing 0 into the composer is not the shortcut.
    type_text(&mut rt, "0");
    assert!(!has_key(&rt, "rail-more-menu"));
}

#[test]
fn more_menu_threads_opens_threads() {
    let mut rt = demo_runtime_keys();
    rt.click("rail-tile-More");
    settle(&mut rt);
    assert!(has_key(&rt, "rail-more-menu"));
    rt.state.record_commands();
    rt.click("more-threads");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenView(ViewKind::Threads)]
    );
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
        [Command::OpenView(ViewKind::Later(LaterTab::InProgress))]
    );
    wait(&mut rt, "later", later_loaded);
    assert!(has_key(&rt, "side-later"));
    assert!(has_key(&rt, "composer"), "the pane keeps the conversation");
}

fn later_tab(s: &State) -> Option<(LaterTab, Vec<String>)> {
    let d = s.view_state().side.as_ref()?;
    let ViewKind::Later(tab) = d.kind else {
        return None;
    };
    let items = d.later()?.iter();
    (d.state == ViewStatus::Ready).then(|| (tab, items.map(|i| i.ts.clone()).collect()))
}

/// Opens tab `slug` and waits for its list.
fn show(rt: &mut Runtime<State>, slug: &str, tab: LaterTab) {
    rt.click(&format!("later-tab-{slug}"));
    wait(rt, slug, move |s| later_tab(s).is_some_and(|l| l.0 == tab));
}

/// The first item's id as its keys spell it, and its ts.
fn first_item(rt: &Runtime<State>) -> (String, String) {
    let d = rt.state.view_state().side.clone().unwrap();
    let i = &d.later().unwrap()[0];
    (format!("{}-{}", i.channel, i.ts), i.ts.clone())
}

fn lists(s: &State, ts: &str) -> bool {
    later_tab(s).is_some_and(|l| l.1.iter().any(|t| t == ts))
}

#[test]
fn complete_moves_an_item_to_completed_and_back() {
    let mut rt = open_later();
    let (id, ts) = first_item(&rt);
    hover(&mut rt, &format!("later-item-{id}"));
    rt.click(&format!("later-complete-{id}"));
    let gone = ts.clone();
    wait(&mut rt, "gone", move |s| {
        later_tab(s).is_some() && !lists(s, &gone)
    });
    show(&mut rt, "completed", LaterTab::Completed);
    let done = ts.clone();
    wait(&mut rt, "completed", move |s| lists(s, &done));
    hover(&mut rt, &format!("later-item-{id}"));
    rt.click(&format!("later-uncomplete-{id}"));
    let back = ts.clone();
    wait(&mut rt, "left completed", move |s| !lists(s, &back));
    show(&mut rt, "progress", LaterTab::InProgress);
    wait(&mut rt, "back", move |s| lists(s, &ts));
}

#[test]
fn each_tab_offers_its_moves_and_shows_the_unbuilt_one_disabled() {
    let mut rt = open_later();
    let (id, _) = first_item(&rt);
    assert!(info(&rt, &format!("later-archive-{id}")).unwrap().disabled);
    show(&mut rt, "archived", LaterTab::Archived);
    let (id, _) = first_item(&rt);
    assert!(
        info(&rt, &format!("later-uncomplete-{id}"))
            .unwrap()
            .disabled
    );
    for action in ["complete", "remind", "archive"] {
        assert!(!has_key(&rt, &format!("later-{action}-{id}")), "{action}");
    }
    rt.state.record_commands();
    hover(&mut rt, &format!("later-item-{id}"));
    rt.click(&format!("later-uncomplete-{id}"));
    assert!(rt.state.sent_commands().is_empty());
    rt.click(&format!("later-remove-{id}"));
    assert!(matches!(
        rt.state.sent_commands(),
        [Command::UnsaveMessage { .. }]
    ));
}

#[test]
fn reopening_later_starts_on_in_progress() {
    let mut rt = open_later();
    show(&mut rt, "completed", LaterTab::Completed);
    rt.click("rail-tile-Home");
    wait(&mut rt, "home", |s| s.view_state().side.is_none());
    rt.click("rail-tile-Later");
    wait(&mut rt, "later", later_loaded);
}
