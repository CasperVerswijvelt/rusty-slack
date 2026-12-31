//! The "Drafts & sent" view. Headless, on demo data: drafts in #general, a DM and a thread.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::{
    Command, ComposerRestore, DetailsTab, Doc, DraftsTab, Status, ViewBody, ViewKind,
};
use std::sync::Arc;
use support::{
    channel, click, count, demo_runtime, demo_runtime_keys, demo_state, has_key, has_text, hover,
    press, settle, type_text, wait, wait_synced,
};

const GENERAL: &str = "CDEMOGEN";
const RANDOM: &str = "CDEMORND";
const DM: &str = "DDEMO4";
const LUNCH: &str = "Lunch on Thursday? I can book a table";
const REPORT: &str = "I can take this one, will report back tomorrow";

fn open_list(rt: &mut Runtime<State>) {
    click(rt, "top-drafts");
    wait(rt, "the drafts", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.drafts().len() >= 3)
    });
}

fn runtime() -> Runtime<State> {
    let mut rt = demo_runtime();
    rt.poll = Some(ui::poll);
    wait_synced(&mut rt);
    rt
}

fn key_of(rt: &Runtime<State>, words: &str) -> String {
    let view = rt.state.view_state().view.as_ref().expect("a view");
    let row = view.drafts().iter().find(|r| r.text.starts_with(words));
    row.expect("a draft").key.clone()
}

fn sends(rt: &Runtime<State>) -> usize {
    count(rt, |c| matches!(c, Command::SendDoc { .. }))
}

/// Presses the row action `what` of the draft `key`.
fn act(rt: &mut Runtime<State>, what: &str, key: &str) {
    hover(rt, &format!("draft-open-{key}"));
    settle(rt);
    click(rt, &format!("draft-{what}-{key}"));
    settle(rt);
}

/// Opens `id` as its sidebar row does (a DM's row may be out of sight).
fn go(rt: &mut Runtime<State>, id: &str) {
    rt.state.open_channel(id);
    shows(rt, id);
}

fn shows(rt: &mut Runtime<State>, id: &str) {
    let id = id.to_string();
    wait(rt, "the conversation", move |s| {
        s.view_state().view.is_none() && s.view_state().selected.as_deref() == Some(id.as_str())
    });
}

#[test]
fn a_row_opens_its_conversation_with_the_text_in_the_focused_box() {
    let mut rt = runtime();
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    click(&mut rt, &format!("draft-open-{key}"));
    shows(&mut rt, DM);
    assert_eq!(rt.state.composer_text(), LUNCH);
    assert!(rt.state.composer_focused());
    assert_eq!(sends(&rt), 0);
}

#[test]
fn a_thread_draft_opens_the_thread_with_the_reply_box_focused() {
    let mut rt = runtime();
    open_list(&mut rt);
    let key = key_of(&rt, "I can take");
    act(&mut rt, "edit", &key);
    wait(&mut rt, "the thread", |s| {
        s.view_state().thread.is_some() && s.view_state().view.is_none()
    });
    assert_eq!(rt.state.thread_composer_text(), REPORT);
    type_text(&mut rt, "!");
    assert_eq!(rt.state.thread_composer_text(), format!("{REPORT}!"));
}

#[test]
fn delete_asks_and_empties_the_composer() {
    let mut rt = runtime();
    // A composer the app already holds.
    go(&mut rt, DM);
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    act(&mut rt, "delete", &key);
    assert!(has_text(&rt, "Delete draft?"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "draft-delete-confirm"));
    assert!(has_key(&rt, &format!("draft-row-{key}")));
    act(&mut rt, "delete", &key);
    press(&mut rt, Key::Enter, Mods::NONE);
    let gone = key.clone();
    wait(&mut rt, "the row to go", move |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.drafts().iter().all(|r| r.key != gone))
    });
    go(&mut rt, DM);
    assert_eq!(rt.state.composer_text(), "");
}

#[test]
fn send_opens_the_conversation_sends_once_and_clears_the_box() {
    let mut rt = runtime();
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    act(&mut rt, "send", &key);
    shows(&mut rt, DM);
    wait(&mut rt, "the send", |s| {
        s.sent_commands()
            .iter()
            .any(|c| matches!(c, Command::SendDoc { .. }))
    });
    settle(&mut rt);
    assert_eq!((sends(&rt), channel(&rt).as_str()), (1, DM));
    assert_eq!(rt.state.composer_text(), "");
}

#[test]
fn going_elsewhere_before_it_shows_sends_nothing() {
    let mut rt = runtime();
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    // Both before the next publish: the send is still waiting.
    hover(&mut rt, &format!("draft-open-{key}"));
    settle(&mut rt);
    rt.poll = None;
    click(&mut rt, &format!("draft-send-{key}"));
    click(&mut rt, RANDOM);
    rt.poll = Some(ui::poll);
    shows(&mut rt, RANDOM);
    go(&mut rt, DM);
    assert_eq!(sends(&rt), 0);
    assert_eq!(rt.state.composer_text(), LUNCH);
}

/// Presses Send on the draft `key` and holds it: nothing follows it until the poll is back.
fn hold_send(rt: &mut Runtime<State>, key: &str) {
    hover(rt, &format!("draft-open-{key}"));
    settle(rt);
    rt.poll = None;
    click(rt, &format!("draft-send-{key}"));
}

fn release(rt: &mut Runtime<State>) {
    rt.poll = Some(ui::poll);
    settle(rt);
}

#[test]
fn a_failed_load_of_its_conversation_drops_the_send() {
    let mut rt = runtime();
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    hold_send(&mut rt, &key);
    rt.state
        .edit_view(|v| v.failed_load = Some((DM.into(), u64::MAX)));
    release(&mut rt);
    shows(&mut rt, DM);
    assert_eq!(sends(&rt), 0);
    assert_eq!(rt.state.composer_text(), LUNCH);
}

#[test]
fn another_error_keeps_the_send_waiting() {
    let mut rt = runtime();
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    hold_send(&mut rt, &key);
    rt.state
        .edit_view(|v| v.status = Status::Error("Could not set your status".into()));
    release(&mut rt);
    shows(&mut rt, DM);
    wait(&mut rt, "the send", |s| {
        let mut sent = s.sent_commands().iter();
        sent.any(|c| matches!(c, Command::SendDoc { .. }))
    });
    assert_eq!(sends(&rt), 1);
}

#[test]
fn an_edit_of_the_waiting_composer_drops_the_send() {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    wait_synced(&mut rt);
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    hold_send(&mut rt, &key);
    shows(&mut rt, DM);
    type_text(&mut rt, "!");
    release(&mut rt);
    assert_eq!(sends(&rt), 0);
    assert_eq!(rt.state.composer_text(), format!("{LUNCH}!"));
}

#[test]
fn a_workspace_switch_drops_the_send() {
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let mut rt = support::launch(state, true);
    rt.poll = Some(ui::poll);
    wait_synced(&mut rt);
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    hold_send(&mut rt, &key);
    let first = rt.state.view_state().team_id.clone();
    click(&mut rt, "workspace-tile-TDEMO2");
    release(&mut rt);
    wait(&mut rt, "the other workspace", |s| {
        s.view_state().team_id != first
    });
    click(&mut rt, "workspace-tile-TDEMO");
    wait(&mut rt, "the first workspace", |s| {
        s.view_state().team_id == first
    });
    shows(&mut rt, DM);
    assert_eq!(sends(&rt), 0);
    assert_eq!(rt.state.composer_text(), LUNCH);
}

#[test]
fn send_of_a_thread_draft_sends_once_into_the_thread() {
    let mut rt = runtime();
    open_list(&mut rt);
    let key = key_of(&rt, "I can take");
    act(&mut rt, "send", &key);
    wait(&mut rt, "the thread", |s| {
        let thread = s.view_state().thread.as_ref();
        s.view_state().view.is_none() && thread.is_some_and(|t| !t.rows.is_empty())
    });
    assert_eq!(sends(&rt), 1);
    let threaded = count(&rt, |c| {
        matches!(c, Command::SendDoc { conversation, thread: Some(ts), .. }
            if key == format!("{conversation}:{ts}"))
    });
    assert_eq!(threaded, 1);
    assert_eq!(rt.state.thread_composer_text(), "");
}

#[test]
fn waiting_files_show_on_the_row_and_delete_takes_them() {
    let tmp = tempfile::tempdir().unwrap();
    let mut rt = runtime();
    go(&mut rt, DM);
    let file = tmp.path().join("draft-file.txt");
    std::fs::write(&file, "x").unwrap();
    rt.drop_files(vec![file.clone()], Some((700.0, 400.0)));
    rt.frame(1.0 / 60.0);
    wait(&mut rt, "the file", |s| {
        s.view_state().pending_files.contains_key(DM)
    });
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    wait(&mut rt, "the count", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.drafts().iter().any(|r| r.files == 1))
    });
    assert!(has_text(&rt, "1 file"));
    act(&mut rt, "delete", &key);
    assert!(has_text(
        &rt,
        "Its file is deleted too. This cannot be undone."
    ));
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the file to go", |s| {
        !s.view_state().pending_files.contains_key(DM)
    });
}

/// Puts `typed`, with its mention taken from the list, after #general's draft.
fn mention_in_general(rt: &mut Runtime<State>, typed: &str) {
    click(rt, GENERAL);
    shows(rt, GENERAL);
    type_text(rt, typed);
    press(rt, Key::Enter, Mods::NONE);
    settle(rt);
    click(rt, RANDOM);
    shows(rt, RANDOM);
}

#[test]
fn a_broadcast_still_asks() {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    wait_synced(&mut rt);
    mention_in_general(&mut rt, " @channel");
    open_list(&mut rt);
    let key = key_of(&rt, "Notes");
    act(&mut rt, "send", &key);
    shows(&mut rt, GENERAL);
    wait(&mut rt, "the question", |s| s.overlay_open());
    assert!(has_key(&rt, "broadcast-confirm"));
    assert_eq!(sends(&rt), 0);
}

#[test]
fn an_absent_person_is_asked_about_once_the_list_is_there() {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    wait_synced(&mut rt);
    mention_in_general(&mut rt, " @barbara");
    open_list(&mut rt);
    let key = key_of(&rt, "Notes");
    act(&mut rt, "send", &key);
    shows(&mut rt, GENERAL);
    wait(&mut rt, "the question", |s| s.overlay_open());
    assert!(has_key(&rt, "absent-confirm"));
    assert_eq!(sends(&rt), 0);
}

#[test]
fn keys_move_the_focus_and_enter_opens() {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    wait_synced(&mut rt);
    open_list(&mut rt);
    // The second row is the thread's draft.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the thread", |s| {
        s.view_state().thread.is_some() && s.view_state().view.is_none()
    });
    assert_eq!(rt.state.thread_composer_text(), REPORT);
}

fn open_sent(rt: &mut Runtime<State>) {
    click(rt, "top-drafts");
    wait(rt, "the view", |s| s.view_state().view.is_some());
    click(rt, "drafts-tab-sent");
    wait(rt, "the sent messages", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| {
            d.kind == ViewKind::Drafts(DraftsTab::Sent)
                && d.sent().is_some_and(|l| !l.rows.is_empty())
        })
    });
}

#[test]
fn a_sent_row_opens_at_its_message() {
    let mut rt = runtime();
    open_sent(&mut rt);
    let row = rt
        .state
        .view_state()
        .view
        .as_ref()
        .unwrap()
        .sent()
        .unwrap()
        .rows[0]
        .clone();
    click(&mut rt, &format!("sent-row-{}-{}", row.channel_id, row.ts));
    shows(&mut rt, &row.channel_id);
    assert_eq!(
        count(&rt, |c| matches!(
            c,
            Command::JumpToMessage { channel, ts, .. }
                if *channel == row.channel_id && *ts == row.ts
        )),
        1
    );
}

#[test]
fn scrolling_to_the_end_loads_the_next_page() {
    let mut rt = runtime();
    open_sent(&mut rt);
    let loaded = |s: &State| {
        let view = s.view_state().view.as_ref();
        view.and_then(|d| d.sent()).map_or(0, |l| l.rows.len())
    };
    let first = loaded(&rt.state);
    for _ in 0..40 {
        rt.wheel(700.0, 400.0, -2000.0);
        settle(&mut rt);
    }
    wait(&mut rt, "page 2", move |s| loaded(s) > first);
}

/// A send leaves the box empty; when its draft is listed again, the row fills the box.
#[test]
fn a_row_fills_a_box_that_a_send_left_empty() {
    let mut rt = runtime();
    go(&mut rt, DM);
    settle(&mut rt);
    rt.state.set_composer_doc(&Doc::default());
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    click(&mut rt, &format!("draft-open-{key}"));
    shows(&mut rt, DM);
    assert_eq!(rt.state.composer_text(), LUNCH);
}

/// An archived channel has no box: the row shows its draft whole and copies it.
#[test]
fn a_draft_that_cannot_be_sent_offers_to_copy_its_text() {
    // Tall enough for the whole Settings tab.
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 1600.0), env);
    rt.poll = Some(ui::poll);
    wait_synced(&mut rt);
    go(&mut rt, RANDOM);
    click(&mut rt, "composer-input");
    type_text(&mut rt, "only copy of this");
    settle(&mut rt);
    click(&mut rt, "header-name");
    wait(&mut rt, "the details", |s| {
        s.view_state().details.as_ref().is_some_and(|d| d.loaded)
    });
    click(&mut rt, "details-tab-settings");
    wait(&mut rt, "the settings", |s| {
        let details = s.view_state().details.as_ref();
        details.is_some_and(|d| d.tab == DetailsTab::Settings)
    });
    settle(&mut rt);
    click(&mut rt, "details-archive");
    settle(&mut rt);
    click(&mut rt, "details-confirm-ok");
    wait(&mut rt, "archived", |s| {
        let details = s.view_state().details.as_ref();
        details.is_some_and(|d| d.is_archived)
    });
    click(&mut rt, "details-close");
    wait(&mut rt, "the bar", |s| {
        let view = s.view_state();
        view.details.is_none() && view.composer_bar.is_some()
    });
    settle(&mut rt);
    open_list(&mut rt);
    settle(&mut rt);
    assert!(has_key(&rt, &format!("draft-full-{RANDOM}")));
    let toasts = |rt: &Runtime<State>| count(rt, |c| matches!(c, Command::ShowToast { .. }));
    let before = toasts(&rt);
    act(&mut rt, "copy", RANDOM);
    assert_eq!(toasts(&rt), before + 1);
    rt.frame(1.0 / 60.0);
    let copied = rt.take_copy_request().expect("a copy");
    assert_eq!(&*copied, "only copy of this");
}

/// Text handed back to a box not built yet (a refused forward's note) joins its stored draft.
#[test]
fn text_handed_back_joins_the_stored_draft() {
    let mut rt = runtime();
    open_list(&mut rt);
    let key = key_of(&rt, "Lunch");
    let mut view = rt.state.view_state().clone();
    view.composer_restores = Arc::new(vec![ComposerRestore {
        key,
        text: "note".into(),
        doc: None,
        seq: 1000,
    }]);
    rt.state.publish_view(Arc::new(view));
    go(&mut rt, DM);
    assert_eq!(rt.state.composer_text(), format!("{LUNCH}\n\nnote"));
}

/// A message that failed is no draft: its row opens its place and leaves the box there alone, and
/// Delete drops the message, not the draft of that box.
#[test]
fn a_failed_message_opens_its_place_and_is_deleted_as_a_message() {
    let mut rt = runtime();
    let list = |rt: &mut Runtime<State>| {
        open_list(rt);
        let mut view = rt.state.view_state().clone();
        let data = Arc::make_mut(view.view.as_mut().unwrap());
        let ViewBody::Drafts(rows) = &mut data.body else {
            panic!("no drafts");
        };
        let mut row = rows.iter().find(|r| r.key == DM).unwrap().clone();
        (row.key, row.failed, row.text) = ("failed-7".into(), Some(7), "lost words".into());
        rows.insert(0, row);
        rt.state.publish_view(Arc::new(view));
        rt.invalidate();
        settle(rt);
    };
    list(&mut rt);
    assert!(has_key(&rt, "draft-failed-failed-7"));
    assert!(has_text(&rt, "Not sent"));
    hover(&mut rt, "draft-open-failed-7");
    settle(&mut rt);
    assert!(!has_key(&rt, "draft-send-failed-7"));
    click(&mut rt, "draft-delete-failed-7");
    settle(&mut rt);
    assert!(has_text(&rt, "Delete message?"));
    press(&mut rt, Key::Enter, Mods::NONE);
    let gone = |c: &Command| matches!(c, Command::DiscardFailed { local_id: 7 });
    assert_eq!(count(&rt, gone), 1);
    settle(&mut rt);
    list(&mut rt);
    click(&mut rt, "draft-open-failed-7");
    shows(&mut rt, DM);
    settle(&mut rt);
    assert_eq!(rt.state.composer_text(), LUNCH);
    assert_eq!(sends(&rt), 0);
}

/// Publishes the Drafts list as `n` copies of the DM's row, keyed `many-{i}`, after `first`.
fn publish_many(rt: &mut Runtime<State>, first: Option<&str>, n: usize) {
    let mut view = rt.state.view_state().clone();
    let data = Arc::make_mut(view.view.as_mut().unwrap());
    let ViewBody::Drafts(rows) = &mut data.body else {
        panic!("no drafts");
    };
    let row = rows[0].clone();
    let keys = (0..n).map(|i| format!("many-{i}"));
    *rows = (first.map(String::from).into_iter().chain(keys))
        .map(|key| {
            let mut r = row.clone();
            r.key = key;
            r
        })
        .collect();
    rt.state.publish_view(Arc::new(view));
    rt.invalidate();
    settle(rt);
}

fn shows_whole(rt: &Runtime<State>, key: &str) -> bool {
    let list = support::info(rt, "drafts-scroll")
        .expect("the list")
        .visible;
    support::info(rt, &format!("draft-row-{key}"))
        .is_some_and(|e| e.visible[3] >= e.rect[3] - 0.5 && e.rect[1] >= list[1] - 0.5)
}

fn wheel_to_end(rt: &mut Runtime<State>) {
    let list = support::info(rt, "drafts-scroll")
        .expect("the list")
        .visible;
    rt.wheel(list[0] + list[2] / 2.0, list[1] + list[3] / 2.0, -100_000.0);
    settle(rt);
}

fn forty_drafts() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    wait_synced(&mut rt);
    open_list(&mut rt);
    publish_many(&mut rt, None, 40);
    rt
}

/// The list is virtual: the focused row is not mounted once the wheel has left it behind.
#[test]
fn a_key_brings_the_focused_row_back_after_the_wheel_left_it() {
    let mut rt = forty_drafts();
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    wheel_to_end(&mut rt);
    assert!(!shows_whole(&rt, "many-1"), "the wheel did not leave it");
    press(&mut rt, Key::Down, Mods::NONE);
    settle(&mut rt);
    assert!(shows_whole(&rt, "many-2"));
    // Its menu too: it hangs from the row.
    wheel_to_end(&mut rt);
    press(&mut rt, Key::Text(" ".into()), Mods::NONE);
    settle(&mut rt);
    assert!(shows_whole(&rt, "many-2"));
    let row = support::info(&rt, "draft-row-many-2")
        .expect("the row")
        .rect;
    let menu = support::info(&rt, "drafts-row-menu")
        .expect("the menu")
        .rect;
    assert!(
        (menu[1] - row[1]).abs() < 100.0,
        "menu {menu:?}, row {row:?}"
    );
}

#[test]
fn a_new_draft_shows_in_a_list_standing_at_its_top() {
    let mut rt = forty_drafts();
    publish_many(&mut rt, Some("new"), 40);
    assert!(shows_whole(&rt, "new"));
}

#[test]
fn a_new_sent_message_shows_in_a_list_standing_at_its_top() {
    let mut rt = demo_runtime();
    wait_synced(&mut rt);
    open_list(&mut rt);
    open_sent(&mut rt);
    let many = |rt: &mut Runtime<State>, ids: Vec<String>| {
        let mut view = rt.state.view_state().clone();
        let data = Arc::make_mut(view.view.as_mut().unwrap());
        let ViewBody::Sent(list) = &mut data.body else {
            panic!("no sent list");
        };
        let row = list.rows[0].clone();
        list.rows = (ids.into_iter())
            .map(|ts| {
                let mut r = row.clone();
                r.ts = ts;
                r
            })
            .collect();
        list.more = false;
        rt.state.publish_view(Arc::new(view));
        rt.invalidate();
        settle(rt);
    };
    let old: Vec<String> = (0..40).map(|i| format!("many-{i}")).collect();
    many(&mut rt, old.clone());
    many(&mut rt, [vec!["new".to_string()], old].concat());
    let ts = |d: &str| format!("sent-row-{}-{d}", row_channel(&rt));
    let list = support::info(&rt, "sent-scroll").expect("the list").visible;
    let row = support::info(&rt, &ts("new")).expect("the new row");
    assert!(row.rect[1] >= list[1] - 0.5, "{:?} {list:?}", row.rect);
}

fn row_channel(rt: &Runtime<State>) -> String {
    let view = rt.state.view_state().view.as_ref().unwrap();
    view.sent().unwrap().rows[0].channel_id.clone()
}
