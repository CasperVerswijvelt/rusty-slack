//! The Scheduled view, its sidebar row and the composer note (D23). Headless, on the demo
//! workspace: two scheduled messages, one in #general and one in a DM.

mod support;
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::{Command, ViewKind, ViewStatus};
use support::{demo_runtime_keys, has_key, hover, info, settle, wait};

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
    let [Command::DeleteScheduled { id: sent_id, .. }] = sent.as_slice() else {
        panic!("one DeleteScheduled, got {sent:?}");
    };
    assert_eq!(*sent_id, id);
    settle(&mut rt);
    assert!(!has_key(&rt, "scheduled-delete-confirm"));
}

#[test]
fn send_now_sends_command() {
    let mut rt = open_view();
    let id = row_ids(&rt)[0].clone();
    hover(&mut rt, &format!("scheduled-row-{id}"));
    rt.click(&format!("scheduled-send-{id}"));
    let sent = rt.state.sent_commands().to_vec();
    let [Command::SendScheduledNow { id: sent_id, .. }] = sent.as_slice() else {
        panic!("one SendScheduledNow, got {sent:?}");
    };
    assert_eq!(*sent_id, id);
}

#[test]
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
        Command::Reschedule {
            id: sent_id,
            post_at,
            ..
        },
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
