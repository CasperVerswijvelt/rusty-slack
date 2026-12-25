//! The Scheduled view, its sidebar row and the composer note (D23). Headless, on the demo
//! workspace: two scheduled messages, one in #general and one in a DM.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, ScheduledCommand, ViewKind, ViewStatus};
use support::{
    demo_runtime_keys, focused_key, has_key, hover, info, press, settle, type_text, wait,
};

const GENERAL: &str = "CDEMOGEN";

fn counted(s: &State) -> bool {
    s.view_state().scheduled_count > 0
}

fn loaded(s: &State) -> bool {
    s.view_state().view.as_ref().is_some_and(|d| {
        d.kind == ViewKind::Scheduled
            && d.state == ViewStatus::Ready
            && d.scheduled().is_some_and(|v| !v.rows.is_empty())
    })
}

fn open_view() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "the scheduled count", counted);
    rt.click("top-scheduled");
    wait(&mut rt, "the scheduled view", loaded);
    rt.state.record_commands();
    rt
}

fn row_ids(rt: &Runtime<State>) -> Vec<String> {
    let d = rt.state.view_state().view.clone().unwrap();
    d.scheduled()
        .unwrap()
        .rows
        .iter()
        .map(|r| r.id.clone())
        .collect()
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn scheduled_row_shows_only_with_count() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "the scheduled count", counted);
    assert!(has_key(&rt, "top-scheduled"));
    rt.state.edit_view(|v| {
        v.scheduled_count = 0;
        v.top_items.retain(|t| t.kind != ViewKind::Scheduled);
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(!has_key(&rt, "top-scheduled"));
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn scheduled_view_lists_soonest_first() {
    let rt = open_view();
    let ids = row_ids(&rt);
    assert_eq!(ids.len(), 2);
    let ys: Vec<f32> = ids
        .iter()
        .map(|id| info(&rt, &format!("scheduled-row-{id}")).expect("row").rect[1])
        .collect();
    assert!(ys[0] < ys[1], "rows in view-data order: {ys:?}");
    // The core sorts: the first row goes before the second.
    let d = rt.state.view_state().view.clone().unwrap();
    let rows = &d.scheduled().unwrap().rows;
    assert_ne!(rows[0].when_label, rows[1].when_label);
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn scheduled_rows_have_dividers() {
    let rt = open_view();
    let ids = row_ids(&rt);
    assert!(!has_key(&rt, &format!("scheduled-divider-{}", ids[0])));
    let r = info(&rt, &format!("scheduled-row-{}", ids[1]))
        .expect("the row")
        .rect;
    let line = info(&rt, &format!("scheduled-divider-{}", ids[1]))
        .expect("a divider above the row")
        .rect;
    assert!((line[3] - 1.0).abs() < 0.01, "{line:?}");
    assert!((line[1] - r[1]).abs() < 0.01, "{line:?} {r:?}");
    assert!(line[2] >= r[2] - 0.5, "{line:?} {r:?}");
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn delete_asks_then_sends_delete() {
    let mut rt = open_view();
    let id = row_ids(&rt)[0].clone();
    hover(&mut rt, &format!("scheduled-row-{id}"));
    rt.click(&format!("scheduled-delete-{id}"));
    settle(&mut rt);
    assert!(has_key(&rt, "scheduled-delete-confirm"));
    assert!(rt.state.sent_commands().is_empty(), "asks first");
    rt.click("scheduled-delete-confirm-delete");
    let sent = rt.state.sent_commands().to_vec();
    let [Command::Scheduled(ScheduledCommand::DeleteScheduled { id: sent_id, .. })] =
        sent.as_slice()
    else {
        panic!("one DeleteScheduled, got {sent:?}");
    };
    assert_eq!(*sent_id, id);
    settle(&mut rt);
    assert!(!has_key(&rt, "scheduled-delete-confirm"));
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn send_now_sends_command() {
    let mut rt = open_view();
    let id = row_ids(&rt)[0].clone();
    hover(&mut rt, &format!("scheduled-row-{id}"));
    rt.click(&format!("scheduled-send-{id}"));
    let sent = rt.state.sent_commands().to_vec();
    let [Command::Scheduled(ScheduledCommand::SendScheduledNow { id: sent_id, .. })] =
        sent.as_slice()
    else {
        panic!("one SendScheduledNow, got {sent:?}");
    };
    assert_eq!(*sent_id, id);
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn reschedule_opens_modal_and_sends() {
    let mut rt = open_view();
    let id = row_ids(&rt)[0].clone();
    hover(&mut rt, &format!("scheduled-row-{id}"));
    rt.click(&format!("scheduled-reschedule-{id}"));
    settle(&mut rt);
    assert!(has_key(&rt, "schedule-modal"));
    assert!(rt.state.sent_commands().is_empty());
    rt.click("schedule-save");
    let sent = rt.state.sent_commands().to_vec();
    let [
        Command::Scheduled(ScheduledCommand::Reschedule {
            id: sent_id,
            post_at,
            ..
        }),
    ] = sent.as_slice()
    else {
        panic!("one Reschedule, got {sent:?}");
    };
    assert_eq!(*sent_id, id);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!(
        *post_at > now + 4 * 60,
        "5 minutes or more ahead: {post_at}"
    );
    settle(&mut rt);
    assert!(!has_key(&rt, "schedule-modal"));
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn composer_note_see_all_opens_view() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "the scheduled count", counted);
    // #firehose has none.
    assert!(!has_key(&rt, "scheduled-note"));
    rt.click(GENERAL);
    wait(&mut rt, "#general's note", |s| {
        s.view_state().scheduled_in_channel > 0
    });
    assert!(has_key(&rt, "scheduled-note"));
    rt.state.record_commands();
    rt.click("scheduled-see-all");
    assert_eq!(
        rt.state.sent_commands().to_vec(),
        [Command::OpenView(ViewKind::Scheduled)]
    );
    wait(&mut rt, "the scheduled view", loaded);
    assert_eq!(rt.state.shown_view(), Some(ViewKind::Scheduled));
}

/// Opens the editor of the first row from its hover toolbar.
fn open_editor(rt: &mut Runtime<State>) -> String {
    let id = row_ids(rt)[0].clone();
    hover(rt, &format!("scheduled-row-{id}"));
    rt.click(&format!("scheduled-edit-{id}"));
    settle(rt);
    assert_eq!(rt.state.scheduled_editing(), Some(id.as_str()));
    assert_eq!(focused_key(rt).as_deref(), Some("scheduled-edit-input"));
    id
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn scheduled_edit_saves_new_text() {
    let mut rt = open_view();
    let id = open_editor(&mut rt);
    let before = rt.state.scheduled_edit_text().unwrap().to_string();
    assert!(!before.is_empty(), "loaded with the row's text");
    // Unchanged: Save sends nothing and closes.
    rt.click("scheduled-edit-save");
    settle(&mut rt);
    assert!(rt.state.sent_commands().is_empty());
    assert_eq!(rt.state.scheduled_editing(), None);

    let id2 = open_editor(&mut rt);
    assert_eq!(id2, id);
    press(&mut rt, Key::End, Mods::NONE);
    type_text(&mut rt, " typo fixed");
    rt.click("scheduled-edit-save");
    let sent = rt.state.sent_commands().to_vec();
    let [Command::Scheduled(ScheduledCommand::EditScheduled { id: sent_id, doc })] =
        sent.as_slice()
    else {
        panic!("one EditScheduled, got {sent:?}");
    };
    assert_eq!(*sent_id, id);
    assert!(doc.to_mrkdwn().ends_with(" typo fixed"), "{doc:?}");
    // Saving: Save waits; the editor stays until core answers.
    settle(&mut rt);
    if rt.state.scheduled_editing().is_some() {
        assert!(info(&rt, "scheduled-edit-save").expect("save").disabled);
    }
    // The demo source replaces the message: the old row goes and the editor with it.
    wait(&mut rt, "the edited row", |s| {
        s.view_state()
            .view
            .as_ref()
            .and_then(|d| d.scheduled())
            .is_some_and(|v| {
                !v.rows.iter().any(|r| r.id == id)
                    && v.rows
                        .iter()
                        .any(|r| r.edit_doc.to_mrkdwn().ends_with(" typo fixed"))
            })
    });
    settle(&mut rt);
    assert_eq!(rt.state.scheduled_editing(), None);
    assert!(!has_key(&rt, "scheduled-edit-input"));
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn scheduled_edit_empty_disables_save() {
    let mut rt = open_view();
    open_editor(&mut rt);
    assert!(!info(&rt, "scheduled-edit-save").expect("save").disabled);
    press(&mut rt, Key::Command('a'), Mods::CMD);
    press(&mut rt, Key::Backspace, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.scheduled_edit_text(), Some(""));
    assert!(info(&rt, "scheduled-edit-save").expect("save").disabled);
    // Enter does not send either.
    press(&mut rt, Key::Enter, Mods::NONE);
    rt.click("scheduled-edit-save");
    assert!(rt.state.sent_commands().is_empty());
    assert!(rt.state.scheduled_editing().is_some());
    // Esc cancels.
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.scheduled_editing(), None);
    assert!(rt.state.sent_commands().is_empty());
}

/// Down focuses the first row, `open` opens its menu, then `downs` more Downs and Enter pick an
/// item.
fn pick(open: Key, downs: usize) -> (Runtime<State>, String) {
    let mut rt = open_view();
    let id = row_ids(&rt)[0].clone();
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert_eq!(rt.state.scheduled_focus(), Some(id.clone()));
    press(&mut rt, open, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "scheduled-row-menu"), "the row menu opens");
    for _ in 0..downs {
        press(&mut rt, Key::Down, Mods::NONE);
    }
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(!rt.state.menu_open());
    (rt, id)
}

#[test]
#[ignore = "scheduling is off (#70)"]
fn scheduled_rows_keyboard_actions() {
    // Up and Down move the focus; Esc closes the menu.
    let mut rt = open_view();
    let ids = row_ids(&rt);
    assert_eq!(rt.state.scheduled_focus(), None, "no focus before a key");
    press(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(rt.state.scheduled_focus(), Some(ids[0].clone()));
    press(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(rt.state.scheduled_focus(), Some(ids[1].clone()));
    press(&mut rt, Key::Down, Mods::NONE);
    assert_eq!(
        rt.state.scheduled_focus(),
        Some(ids[1].clone()),
        "stops at the end"
    );
    press(&mut rt, Key::Up, Mods::NONE);
    assert_eq!(rt.state.scheduled_focus(), Some(ids[0].clone()));
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "scheduled-row-menu"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!rt.state.menu_open());
    assert!(rt.state.sent_commands().is_empty());

    // Send now: the first item.
    let (rt, id) = pick(Key::Enter, 0);
    let sent = rt.state.sent_commands().to_vec();
    let [Command::Scheduled(ScheduledCommand::SendScheduledNow { id: sent_id, .. })] =
        sent.as_slice()
    else {
        panic!("one SendScheduledNow, got {sent:?}");
    };
    assert_eq!(*sent_id, id);

    // Edit, opened with Space.
    let (mut rt, id) = pick(Key::Text(" ".into()), 1);
    assert_eq!(rt.state.scheduled_editing(), Some(id.as_str()));
    press(&mut rt, Key::End, Mods::NONE);
    type_text(&mut rt, "!");
    press(&mut rt, Key::Enter, Mods::NONE);
    let sent = rt.state.sent_commands().to_vec();
    let [Command::Scheduled(ScheduledCommand::EditScheduled { id: sent_id, .. })] = sent.as_slice()
    else {
        panic!("one EditScheduled, got {sent:?}");
    };
    assert_eq!(*sent_id, id);

    // Reschedule.
    let (mut rt, id) = pick(Key::Enter, 2);
    assert!(has_key(&rt, "schedule-modal"));
    rt.click("schedule-save");
    let sent = rt.state.sent_commands().to_vec();
    let [Command::Scheduled(ScheduledCommand::Reschedule { id: sent_id, .. })] = sent.as_slice()
    else {
        panic!("one Reschedule, got {sent:?}");
    };
    assert_eq!(*sent_id, id);

    // Delete asks first; Enter confirms.
    let (mut rt, id) = pick(Key::Enter, 3);
    assert!(has_key(&rt, "scheduled-delete-confirm"));
    assert!(rt.state.sent_commands().is_empty());
    press(&mut rt, Key::Enter, Mods::NONE);
    let sent = rt.state.sent_commands().to_vec();
    let [Command::Scheduled(ScheduledCommand::DeleteScheduled { id: sent_id, .. })] =
        sent.as_slice()
    else {
        panic!("one DeleteScheduled, got {sent:?}");
    };
    assert_eq!(*sent_id, id);
}
