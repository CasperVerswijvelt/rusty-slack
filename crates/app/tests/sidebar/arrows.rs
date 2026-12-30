//! The sidebar and the rail are one Tab stop each: arrows move the focus in them, and only Enter
//! or Space opens.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use support::{demo_runtime_keys, focused_key, press, settle, wait_synced};

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    rt
}

fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key, Mods::NONE);
    settle(rt);
}

/// The focused element's path, empty with none.
fn path(rt: &Runtime<State>) -> String {
    let found = rt.elements().into_iter().find(|e| e.focused);
    found.map_or_else(String::new, |e| e.path)
}

fn in_rows(rt: &Runtime<State>) -> bool {
    path(rt).contains("/sidebar-rows/")
}

fn selected(rt: &Runtime<State>) -> String {
    rt.state
        .view_state()
        .selected
        .clone()
        .expect("a conversation")
}

/// Shift+Tab or Tab until the focus is in the sidebar's rows.
fn enter_rows(rt: &mut Runtime<State>) {
    rt.update(|_, tx| tx.focus("sidebar-compose", true));
    key(rt, Key::Tab);
    assert!(in_rows(rt), "{}", path(rt));
}

#[test]
fn the_rows_are_one_tab_stop_entered_on_the_open_conversation_then_on_the_last_row() {
    let mut rt = ready();
    let open = selected(&rt);
    enter_rows(&mut rt);
    assert_eq!(focused_key(&rt), Some(open.clone()));
    key(&mut rt, Key::Down);
    let next = focused_key(&rt).expect("a row");
    assert_ne!(next, open);
    key(&mut rt, Key::Tab);
    assert!(!in_rows(&rt), "Tab leaves: {}", path(&rt));
    press(&mut rt, Key::Tab, Mods::SHIFT);
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(next), "back on the last row");
}

#[test]
fn arrows_move_over_rows_and_headers_and_only_enter_or_space_opens() {
    let mut rt = ready();
    let open = selected(&rt);
    enter_rows(&mut rt);
    let mut seen = Vec::new();
    key(&mut rt, Key::Home);
    loop {
        let at = focused_key(&rt).expect("a row");
        if seen.last() == Some(&at) {
            break;
        }
        assert!(in_rows(&rt));
        seen.push(at);
        key(&mut rt, Key::Down);
    }
    assert_eq!(selected(&rt), open, "arrows open nothing");
    assert!(seen.iter().any(|k| k.starts_with("top-")), "{seen:?}");
    assert!(
        seen.iter().any(|k| k.starts_with("section-header-")),
        "{seen:?}"
    );
    assert!(seen.iter().any(|k| k == "add-channels"), "{seen:?}");
    key(&mut rt, Key::Home);
    assert_eq!(focused_key(&rt).as_ref(), seen.first());
    key(&mut rt, Key::End);
    assert_eq!(focused_key(&rt).as_ref(), seen.last());
    key(&mut rt, Key::Up);
    assert_eq!(focused_key(&rt).as_ref(), seen.get(seen.len() - 2));

    for press_it in [Key::Enter, Key::Text(" ".into())] {
        let mut rt = ready();
        enter_rows(&mut rt);
        key(&mut rt, Key::Down);
        let row = focused_key(&rt).expect("a row");
        key(&mut rt, press_it.clone());
        support::wait(&mut rt, "the conversation", |s| {
            s.view_state().selected.as_ref() == Some(&row)
        });
        assert_eq!(selected(&rt), row, "{press_it:?}");
    }
}

#[test]
fn left_folds_a_section_header_and_right_unfolds_it() {
    let mut rt = ready();
    let section = rt.state.view_state().sections[0].id.clone();
    let header = format!("section-header-{section}");
    let collapsed = |rt: &Runtime<State>| {
        let all = &rt.state.view_state().sections;
        all.iter().find(|s| s.id == section).unwrap().collapsed
    };
    rt.update(|_, tx| tx.focus(header.clone(), true));
    for (arrow, folded) in [
        (Key::Left, true),
        (Key::Left, true),
        (Key::Right, false),
        (Key::Right, false),
    ] {
        key(&mut rt, arrow.clone());
        support::wait(&mut rt, "the fold", |s| {
            let all = &s.view_state().sections;
            all.iter().any(|x| x.id == section && x.collapsed == folded)
        });
        assert_eq!(collapsed(&rt), folded, "{arrow:?}");
        assert_eq!(focused_key(&rt), Some(header.clone()));
    }
}

#[test]
fn a_focused_row_that_folds_away_leaves_the_focus_in_the_sidebar() {
    let mut rt = ready();
    let open = selected(&rt);
    let (section, row) = (rt.state.view_state().sections.iter())
        .find_map(|s| {
            let free = |r: &&slack_core::ChannelRow| r.id != open && !r.out_of_sight && !r.unread;
            let row = s.rows.iter().find(free)?;
            Some((s.id.clone(), row.id.clone()))
        })
        .expect("a row");
    rt.update(|_, tx| tx.focus(row.clone(), true));
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(row.clone()));
    rt.click(&format!("section-header-{section}"));
    support::wait(&mut rt, "the fold", |s| {
        let all = &s.view_state().sections;
        all.iter().any(|x| x.id == section && x.collapsed)
    });
    for _ in 0..3 {
        settle(&mut rt);
    }
    assert!(!support::has_key(&rt, &row), "the row is gone");
    assert!(in_rows(&rt), "the focus is at {:?}", path(&rt));
}

#[test]
fn arrows_on_a_row_beside_a_view_move_the_focus_not_the_views_cursor() {
    let mut rt = ready();
    let scheduled = slack_core::ViewKind::Scheduled;
    rt.state.send(slack_core::Command::OpenView(scheduled));
    support::wait(&mut rt, "the view", |s| s.view_state().view.is_some());
    enter_rows(&mut rt);
    let at = focused_key(&rt);
    key(&mut rt, Key::Down);
    assert!(in_rows(&rt), "{}", path(&rt));
    assert_ne!(focused_key(&rt), at);
    key(&mut rt, Key::Enter);
    assert!(!support::has_key(&rt, "scheduled-menu-send"));
}

/// Opens the pane view or side list `kind`.
fn open(rt: &mut Runtime<State>, kind: slack_core::ViewKind) {
    rt.state.send(slack_core::Command::OpenView(kind));
    support::wait(rt, "the view", |s| {
        let v = s.view_state();
        let shown = v.view.iter().chain(v.side.iter());
        shown
            .into_iter()
            .any(|d| d.kind == kind && d.state == slack_core::ViewStatus::Ready)
    });
}

/// The keys of the first two rows of the side list.
fn side_rows(rt: &Runtime<State>) -> [String; 2] {
    // A Later row's key is not spelled by its data: take the drawn ones, top first.
    let mut drawn: Vec<(f32, String)> = (rt.elements().into_iter())
        .filter_map(|e| {
            let key = e.key.filter(|k| k.starts_with("later-item-"))?;
            Some((e.rect[1], key))
        })
        .collect();
    if !drawn.is_empty() {
        drawn.sort_by(|a, b| a.0.total_cmp(&b.0));
        // An item and its row share the key.
        drawn.dedup_by(|a, b| a.1 == b.1);
        return [drawn[0].1.clone(), drawn[1].1.clone()];
    }
    let side = rt.state.view_state().side.as_ref().expect("a side list");
    let rows: Vec<String> = match side.activity() {
        Some(a) => (a.items.iter())
            .map(|i| format!("activity-item-{}", i.key))
            .collect(),
        None => (side.dms().iter())
            .map(|r| format!("dm-row-{}", r.id))
            .collect(),
    };
    [rows[0].clone(), rows[1].clone()]
}

#[test]
fn arrows_on_a_side_row_move_the_focus_not_the_cursor_behind_it() {
    use slack_core::{ActivityFilter, LaterTab, ViewKind};
    let unreads = Some(ViewKind::Unreads);
    for (view, side) in [
        (unreads, ViewKind::Dms),
        (None, ViewKind::Activity(ActivityFilter::All)),
        (unreads, ViewKind::Later(LaterTab::InProgress)),
    ] {
        let mut rt = ready();
        // The side list first: opening one closes a pane view.
        open(&mut rt, side);
        if let Some(view) = view {
            open(&mut rt, view);
        }
        settle(&mut rt);
        assert_eq!(rt.state.view_state().view.is_some(), view.is_some());
        let [first, next] = side_rows(&rt);
        rt.update(|_, tx| tx.focus(first.clone(), true));
        settle(&mut rt);
        key(&mut rt, Key::Down);
        assert_eq!(focused_key(&rt), Some(next), "{side:?}");
        key(&mut rt, Key::Up);
        assert_eq!(focused_key(&rt), Some(first), "{side:?}");
    }
}

#[test]
fn enter_on_a_side_row_beside_scheduled_opens_the_row() {
    let mut rt = ready();
    open(&mut rt, slack_core::ViewKind::Dms);
    open(&mut rt, slack_core::ViewKind::Scheduled);
    settle(&mut rt);
    assert!(rt.state.view_state().view.is_some());
    let [first, next] = side_rows(&rt);
    rt.update(|_, tx| tx.focus(first, true));
    settle(&mut rt);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Enter);
    assert!(!support::has_key(&rt, "scheduled-menu-send"));
    let id = next.strip_prefix("dm-row-").expect("a DM row");
    support::wait(&mut rt, "the conversation", |s| {
        s.view_state().selected.as_deref() == Some(id)
    });
}

#[test]
fn down_on_the_mentions_tab_moves_the_activity_cursor() {
    use slack_core::{ActivityFilter, Command, ViewKind};
    let mut rt = ready();
    open(&mut rt, ViewKind::Activity(ActivityFilter::All));
    settle(&mut rt);
    rt.update(|_, tx| tx.focus("activity-tab-mentions", true));
    key(&mut rt, Key::Enter);
    let mentions = ViewKind::Activity(ActivityFilter::Mentions);
    support::wait(&mut rt, "the tab", |s| {
        let side = s.view_state().side.as_ref();
        side.is_some_and(|d| d.kind == mentions && d.state == slack_core::ViewStatus::Ready)
    });
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some("activity-tab-mentions"));
    let side = rt.state.view_state().side.as_ref().expect("a side list");
    let second = side.activity().expect("Activity").items[1].key.clone();
    // The first Down shows the cursor, the second moves it.
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    rt.state.record_commands();
    key(&mut rt, Key::Enter);
    let opened = Command::OpenActivityItem { key: second };
    assert!(rt.state.sent_commands().contains(&opened));
}

#[test]
fn down_on_a_side_header_control_moves_the_unreads_cursor() {
    use slack_core::{Command, ViewKind};
    let mut rt = ready();
    open(&mut rt, ViewKind::Dms);
    open(&mut rt, ViewKind::Unreads);
    settle(&mut rt);
    let view = rt.state.view_state().view.as_ref().expect("a view");
    let channel = view.unreads()[1].channel.clone();
    rt.update(|_, tx| tx.focus("side-unreads", true));
    settle(&mut rt);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    // Esc marks the group under the cursor.
    rt.state.record_commands();
    key(&mut rt, Key::Escape);
    let marked = Command::MarkGroupRead { channel };
    assert!(rt.state.sent_commands().contains(&marked));
}

#[test]
fn the_rail_is_one_tab_stop_that_presses_on_enter() {
    let mut rt = ready();
    rt.update(|_, tx| tx.focus("rail-tile-Home", true));
    settle(&mut rt);
    key(&mut rt, Key::Down);
    assert_eq!(focused_key(&rt).as_deref(), Some("rail-tile-DMs"));
    assert!(rt.state.view_state().side.is_none(), "arrows open nothing");
    key(&mut rt, Key::Enter);
    support::wait(&mut rt, "Enter presses", |s| s.view_state().side.is_some());
    settle(&mut rt);
    key(&mut rt, Key::Tab);
    assert!(!path(&rt).contains("/rail/"), "{}", path(&rt));
}

#[test]
fn left_on_a_section_header_folds_the_section_beside_the_unreads_view() {
    let mut rt = ready();
    let unreads = slack_core::ViewKind::Unreads;
    rt.state.send(slack_core::Command::OpenView(unreads));
    support::wait(&mut rt, "the view", |s| s.view_state().view.is_some());
    let section = rt.state.view_state().sections[0].id.clone();
    let header = format!("section-header-{section}");
    rt.update(|_, tx| tx.focus(header.clone(), true));
    settle(&mut rt);
    for (arrow, folded) in [(Key::Left, true), (Key::Right, false)] {
        key(&mut rt, arrow);
        support::wait(&mut rt, "the fold", |s| {
            let all = &s.view_state().sections;
            all.iter().any(|x| x.id == section && x.collapsed == folded)
        });
    }
}

#[test]
fn a_typed_letter_jumps_to_the_row_that_starts_with_it() {
    let mut rt = ready();
    let rows = |rt: &Runtime<State>| {
        let all = rt.state.view_state().sections.iter();
        let shown = all.filter(|s| !s.collapsed).flat_map(|s| s.rows.clone());
        shown
            .filter(|r| !r.out_of_sight)
            .map(|r| (r.id.clone(), r.name.to_lowercase()))
            .collect::<Vec<_>>()
    };
    let all = rows(&rt);
    let first = &all[0];
    let letter = |name: &str| name.chars().next().unwrap();
    let to = (all.iter().skip(1))
        .find(|(_, name)| letter(name) != letter(&first.1))
        .expect("another letter")
        .clone();
    rt.update(|_, tx| tx.focus(first.0.clone(), true));
    settle(&mut rt);
    key(&mut rt, Key::Text(letter(&to.1).to_string()));
    assert_eq!(focused_key(&rt), Some(to.0));
    assert_eq!(rt.state.composer_text(), "", "the box hears nothing");
}
