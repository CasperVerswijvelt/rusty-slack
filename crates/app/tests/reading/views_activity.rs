//! The DMs and Activity lists in the sidebar column (D21), their rail items and keys (phase 5
//! T10, T10b). Headless, on the demo workspace.

use crate::support;
use rune::{Color, Key, Mods, Runtime};
use rusty_slack::ui::{State, theme};
use slack_core::{ActivityFilter, Command, ViewKind, ViewStatus};
use support::{demo_runtime_keys, has_key, info, press, settle, type_text, wait};

const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

fn dms_loaded(s: &State) -> bool {
    s.view_state().side.as_ref().is_some_and(|d| {
        d.kind == ViewKind::Dms && d.state == ViewStatus::Ready && !d.dms().is_empty()
    })
}

fn activity_loaded(s: &State) -> bool {
    s.view_state().side.as_ref().is_some_and(|d| {
        matches!(d.kind, ViewKind::Activity(_))
            && d.state == ViewStatus::Ready
            && d.activity().is_some_and(|a| !a.items.is_empty())
    })
}

fn open_activity() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('m'), CMD_SHIFT);
    wait(&mut rt, "activity", activity_loaded);
    rt
}

/// The shown Activity items as (key, unread).
fn items(rt: &Runtime<State>) -> Vec<(String, bool)> {
    let d = rt.state.view_state().side.clone().unwrap();
    d.activity()
        .unwrap()
        .items
        .iter()
        .map(|i| (i.key.clone(), i.unread))
        .collect()
}

/// Moves the focus to the first item whose unread state is `unread`; its key.
fn focus_item(rt: &mut Runtime<State>, unread: bool) -> String {
    let list = items(rt);
    let at = list
        .iter()
        .position(|(_, u)| *u == unread)
        .expect("such an item");
    // The first Down only shows the focus on the first item.
    let downs = if at > 0 { at + 1 } else { 0 };
    for _ in 0..downs {
        press(rt, Key::Down, Mods::NONE);
    }
    rt.state.record_commands();
    list[at].0.clone()
}

#[test]
fn cmd_shift_k_opens_dms() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('k'), CMD_SHIFT);
    assert_eq!(rt.state.sent_commands(), [Command::OpenView(ViewKind::Dms)]);
    wait(&mut rt, "dms", dms_loaded);
    assert!(has_key(&rt, "side-dms"));
    assert!(
        !has_key(&rt, "sidebar-rows"),
        "the list replaces the channel sidebar"
    );
    assert!(has_key(&rt, "composer"), "the pane keeps the conversation");
    // The rail's DMs item is the current place now: nothing to press.
    rt.state.record_commands();
    rt.click("rail-tile-DMs");
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn dms_row_opens_conversation() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('k'), CMD_SHIFT);
    wait(&mut rt, "dms", dms_loaded);
    let d = rt.state.view_state().side.clone().unwrap();
    let id = d.dms()[0].id.clone();
    rt.state.record_commands();
    rt.click(&format!("dm-row-{id}"));
    assert_eq!(rt.state.sent_commands(), [Command::OpenChannel(id.clone())]);
    wait(&mut rt, "the conversation", |s| {
        s.view_state().selected.as_deref() == Some(id.as_str())
    });
    // The list stays, with the open conversation's row filled as selected.
    settle(&mut rt);
    assert!(dms_loaded(&rt.state));
    let fill = |rt: &Runtime<State>, id: &str| info(rt, &format!("dm-row-{id}")).unwrap().fill;
    assert_ne!(fill(&rt, &id), Color::TRANSPARENT);
    assert_eq!(fill(&rt, &d.dms()[1].id), Color::TRANSPARENT);
}

#[test]
fn cmd_shift_m_opens_activity() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('m'), CMD_SHIFT);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenView(ViewKind::Activity(ActivityFilter::All))]
    );
    wait(&mut rt, "activity", activity_loaded);
    assert!(has_key(&rt, "side-activity"));
    assert!(has_key(&rt, "composer"), "the pane keeps the conversation");
    let (key, _) = items(&rt)[0].clone();
    assert!(has_key(&rt, &format!("activity-item-{key}")));
}

#[test]
fn activity_filter_tabs_send_filter() {
    let mut rt = open_activity();
    for (tab, filter) in [
        ("mentions", ActivityFilter::Mentions),
        ("threads", ActivityFilter::Threads),
        ("reactions", ActivityFilter::Reactions),
        ("all", ActivityFilter::All),
    ] {
        rt.state.record_commands();
        rt.click(&format!("activity-tab-{tab}"));
        assert_eq!(
            rt.state.sent_commands(),
            [Command::OpenView(ViewKind::Activity(filter))],
            "{tab}"
        );
        wait(&mut rt, "filtered", move |s| {
            s.view_state()
                .side
                .as_ref()
                .is_some_and(|d| d.kind == ViewKind::Activity(filter) && d.activity().is_some())
        });
    }
}

#[test]
fn activity_r_marks_read() {
    let mut rt = open_activity();
    let key = focus_item(&mut rt, true);
    press(&mut rt, Key::Text("r".into()), Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::ActivityMarkRead { key, read: true }]
    );
}

#[test]
fn activity_r_on_read_item_marks_unread() {
    let mut rt = open_activity();
    let key = focus_item(&mut rt, false);
    press(&mut rt, Key::Text("r".into()), Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::ActivityMarkRead { key, read: false }]
    );
}

#[test]
fn activity_c_clears() {
    let mut rt = open_activity();
    let key = focus_item(&mut rt, true);
    press(&mut rt, Key::Text("c".into()), Mods::NONE);
    assert_eq!(rt.state.sent_commands(), [Command::ActivityClear { key }]);
}

#[test]
fn activity_x_clears_as_c_does() {
    let mut rt = open_activity();
    let key = focus_item(&mut rt, false);
    rt.state.record_commands();
    press(&mut rt, Key::Text("x".into()), Mods::NONE);
    assert_eq!(rt.state.sent_commands(), [Command::ActivityClear { key }]);
}

#[test]
fn activity_enter_opens_item() {
    let mut rt = open_activity();
    let key = focus_item(&mut rt, true);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenActivityItem { key: key.clone() }]
    );
    // A click opens it the same way.
    let (other, _) = items(&rt)[1].clone();
    rt.state.record_commands();
    rt.click(&format!("activity-item-{other}"));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenActivityItem { key: other }]
    );
}

#[test]
fn activity_keys_ignored_while_typing() {
    let mut rt = open_activity();
    rt.state.record_commands();
    // The search field has the focus: R and C are letters.
    press(&mut rt, Key::Command('f'), Mods::CMD);
    assert!(rt.state.search_focused());
    type_text(&mut rt, "r");
    type_text(&mut rt, "c");
    settle(&mut rt);
    assert!(
        !rt.state.sent_commands().iter().any(|c| matches!(
            c,
            Command::ActivityMarkRead { .. } | Command::ActivityClear { .. }
        )),
        "typing marks and clears nothing"
    );
    assert!(
        rt.state.search_text().ends_with("rc"),
        "typed into the field"
    );
}

#[test]
fn rail_activity_badge_shows_count() {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "the unread count", |s| {
        s.view_state().activity_unread > 0
    });
    let n = rt.state.view_state().activity_unread;
    assert!(has_key(&rt, "rail-activity-badge"));
    let badge = info(&rt, "rail-activity-badge").unwrap();
    // The measured badge: 12 wide by 13 tall for one digit.
    assert!(
        (badge.rect[3] - theme::RAIL_BADGE_H).abs() < 0.5,
        "height {:?}",
        badge.rect
    );
    if n < 10 {
        assert!(
            (badge.rect[2] - theme::RAIL_BADGE_W).abs() < 0.5,
            "width {:?}",
            badge.rect
        );
    }
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(&n.to_string())),
        "the count is drawn"
    );
}

#[test]
fn home_rail_restores_channel_sidebar() {
    let mut rt = open_activity();
    assert!(!has_key(&rt, "sidebar-rows"));
    rt.state.record_commands();
    rt.click("rail-tile-Home");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenView(ViewKind::Home)]
    );
    wait(&mut rt, "the channel sidebar", |s| {
        s.view_state().side.is_none()
    });
    settle(&mut rt);
    assert!(has_key(&rt, "sidebar-rows"));
    assert!(!has_key(&rt, "side-activity"));
}

#[test]
fn side_list_keeps_conversation_open() {
    let mut rt = demo_runtime_keys();
    press(&mut rt, Key::Command('k'), CMD_SHIFT);
    wait(&mut rt, "dms", dms_loaded);
    let channel = rt
        .state
        .view_state()
        .selected
        .clone()
        .expect("a conversation");
    // Esc marks the conversation beside the list read: it is open.
    rt.state.record_commands();
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_eq!(rt.state.sent_commands(), [Command::MarkRead { channel }]);
}

#[test]
fn activity_keys_yield_to_a_focused_message() {
    let mut rt = open_activity();
    // Focus the composer, then Up focuses the newest message.
    rt.click("composer");
    press(&mut rt, Key::Up, Mods::SHIFT);
    settle(&mut rt);
    let newest = rt.state.focused_message().map(str::to_string);
    assert!(newest.is_some(), "a message has the focus");
    rt.state.record_commands();
    press(&mut rt, Key::Up, Mods::NONE);
    assert_ne!(rt.state.focused_message().map(str::to_string), newest);
    assert!(rt.state.focused_message().is_some());
    // Enter and C are the message's, not the list's.
    press(&mut rt, Key::Text("c".into()), Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    assert!(
        !rt.state.sent_commands().iter().any(|c| matches!(
            c,
            Command::ActivityClear { .. } | Command::OpenActivityItem { .. }
        )),
        "{:?}",
        rt.state.sent_commands()
    );
}

#[test]
fn activity_down_then_enter_opens_the_focused_item() {
    let mut rt = open_activity();
    let (second, _) = items(&rt)[1].clone();
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    rt.state.record_commands();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenActivityItem { key: second }]
    );
}

#[test]
fn activity_enter_opens_the_focused_item_after_items_shift() {
    let mut rt = open_activity();
    let (second, _) = items(&rt)[1].clone();
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    // A new item arrives at the top: the focused one is now at index 2.
    rt.state.edit_view(|v| {
        let Some(slack_core::ViewBody::Activity(a)) = v
            .side
            .as_mut()
            .map(|d| &mut std::sync::Arc::make_mut(d).body)
        else {
            panic!("activity")
        };
        let mut new = a.items[0].clone();
        new.key = "new-top".into();
        a.items.insert(0, new);
    });
    rt.invalidate();
    rt.frame(1.0 / 60.0);
    rt.state.record_commands();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenActivityItem { key: second }]
    );
}

#[test]
fn the_filter_menu_keeps_only_vips() {
    let mut rt = open_activity();
    let vip_only = |s: &State| {
        let side = s.view_state().side.as_ref();
        side.and_then(|d| d.activity()).map(|a| a.vip_only)
    };
    for on in [true, false] {
        rt.click("side-kinds");
        settle(&mut rt);
        rt.click("kind-vip");
        wait(&mut rt, "the choice", move |s| vip_only(s) == Some(on));
        let name = info(&rt, "side-kinds").expect("the button").label;
        let marked = name.is_some_and(|n| n.ends_with("only your VIPs"));
        assert_eq!(marked, on);
    }
}
