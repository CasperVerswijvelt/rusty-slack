//! New message (Cmd+N, the compose icon): the To field with people chips, then Send. Headless, on
//! the main demo.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Doc};
use support::{count, demo_runtime_keys, focused_key, has_key, press, settle, type_text, wait};

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt
}

fn open(rt: &mut Runtime<State>) {
    press(rt, Key::Command('n'), Mods::CMD);
}

/// Types `query` in the To field, waits for core's people and picks the first with Enter.
/// Returns its id.
fn pick(rt: &mut Runtime<State>, query: &str) -> String {
    type_text(rt, query);
    // Core's answer for this query (the last one may still be on screen): someone not chipped
    // yet whose name has the query.
    let matches = |s: &State| {
        let chips = s.new_message_people().unwrap_or_default();
        let has = |n: &str| n.to_lowercase().contains(query);
        s.view_state()
            .people
            .iter()
            .find(|p| !chips.contains(&p.id) && (has(&p.name) || has(&p.real_name)))
            .map(|p| p.id.clone())
    };
    wait(rt, "the people", |s| matches(s).is_some());
    let id = rt
        .state
        .view_state()
        .people
        .iter()
        .find(|p| {
            rt.state
                .new_message_people()
                .is_some_and(|c| !c.contains(&p.id))
        })
        .map(|p| p.id.clone())
        .unwrap();
    assert!(has_key(rt, &format!("new-person-{id}")), "the dropdown row");
    press(rt, Key::Enter, Mods::NONE);
    id
}

#[test]
fn cmd_n_opens_new_message() {
    let mut rt = ready();
    assert!(!has_key(&rt, "new-message-header"));
    open(&mut rt);
    assert!(has_key(&rt, "new-message-header"));
    assert!(has_key(&rt, "new-message-hint"), "the empty-state hint");
    assert_eq!(focused_key(&rt).as_deref(), Some("new-message-to"));
    assert!(has_key(&rt, "composer-input"), "the normal composer below");
}

#[test]
fn compose_icon_opens_new_message() {
    let mut rt = ready();
    rt.click("sidebar-compose");
    rt.frame(1.0 / 60.0);
    assert!(has_key(&rt, "new-message-header"));
    assert_eq!(focused_key(&rt).as_deref(), Some("new-message-to"));
}

#[test]
fn to_field_search_and_enter_adds_chip() {
    let mut rt = ready();
    open(&mut rt);
    type_text(&mut rt, "gr");
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::PeopleSearch { query: "gr".into() })
    );
    // Enter takes the first row.
    wait(&mut rt, "the people", |s| !s.view_state().people.is_empty());
    press(&mut rt, Key::Enter, Mods::NONE);
    let id = rt.state.new_message_people().unwrap().remove(0);
    assert_eq!(rt.state.new_message_people(), Some(vec![id.clone()]));
    assert!(has_key(&rt, &format!("new-chip-{id}")));
    assert!(!has_key(&rt, "new-message-dropdown"), "the query is empty");
    // Nobody is picked twice.
    type_text(&mut rt, "gr");
    wait(&mut rt, "the people", |s| {
        s.view_state().people.iter().any(|p| p.id == id)
    });
    assert!(!has_key(&rt, &format!("new-person-{id}")));
}

#[test]
fn backspace_removes_last_chip() {
    let mut rt = ready();
    open(&mut rt);
    let first = pick(&mut rt, "gr");
    let second = pick(&mut rt, "ad");
    assert_ne!(first, second);
    assert_eq!(
        rt.state.new_message_people(),
        Some(vec![first.clone(), second])
    );
    press(&mut rt, Key::Backspace, Mods::NONE);
    assert_eq!(rt.state.new_message_people(), Some(vec![first]));
}

#[test]
fn cmd_n_two_people_opens_group_dm_and_sends() {
    let mut rt = ready();
    let before = rt.state.view_state().selected.clone();
    open(&mut rt);
    let first = pick(&mut rt, "gr");
    let second = pick(&mut rt, "ad");
    rt.click("composer-input");
    type_text(&mut rt, "hello both");
    press(&mut rt, Key::Enter, Mods::NONE);
    let sent = Command::OpenDmAndSendDoc {
        users: vec![first, second],
        doc: Doc::from_mrkdwn("hello both"),
    };
    assert_eq!(count(&rt, |c| *c == sent), 1);
    wait(&mut rt, "the group DM", |s| {
        s.view_state().selected != before && s.view_state().messages.iter().any(|m| m.is_own)
    });
    assert!(!has_key(&rt, "new-message-header"), "the pane closed");
}

#[test]
fn esc_closes_new_message() {
    let mut rt = ready();
    open(&mut rt);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "new-message-header"));
    assert_eq!(focused_key(&rt).as_deref(), Some("composer-input"));
    // Opening a conversation closes it too.
    open(&mut rt);
    rt.click("CDEMOENG");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    assert!(!has_key(&rt, "new-message-header"));
}
