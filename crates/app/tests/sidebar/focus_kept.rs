//! A row's menu can take away the row with the focus: it is held, or the focus moves on.
//! Headless, on the demo workspace.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Show};
use support::folds::answered;
use support::{demo_runtime_keys, focused_key, has_key, press, settle, wait_synced};

const ENG: &str = "CDEMOENG";
const DM: &str = "DDEMO2";

/// The sidebar's rows in sight, top to bottom.
fn rows(rt: &Runtime<State>) -> Vec<String> {
    let v = rt.state.view_state();
    (v.sections.iter().flat_map(|s| &s.rows))
        .filter(|r| !r.out_of_sight)
        .map(|r| r.id.clone())
        .collect()
}

/// Picks a filter from the Manage menu and takes the pointer off the sidebar again.
fn filter(rt: &mut Runtime<State>, item: &str, want: Show) {
    rt.click("sidebar-manage");
    settle(rt);
    support::hover(rt, "manage-filter");
    settle(rt);
    rt.click(item);
    rt.pointer_move(700.0, 400.0);
    answered(rt, "the filter", |s| s.view_state().show == want);
    settle(rt);
}

/// Opens the menu of the row `id` by the keys and picks the item `keys` lead to.
fn pick(rt: &mut Runtime<State>, id: &str, keys: &[Key]) {
    rt.update(|_, tx| tx.focus(id, true));
    rt.frame(1.0 / 60.0);
    press(rt, Key::ContextMenu, Mods::NONE);
    settle(rt);
    for key in keys {
        press(rt, key.clone(), Mods::NONE);
    }
    settle(rt);
}

#[test]
fn a_rows_menu_does_not_drop_the_focus() {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    filter(&mut rt, "manage-filter-unreads", Show::Unreads);
    // Read under "Unreads only", the row stays while it has the focus.
    // "Mark as read" is under the window and details items, where the menu starts.
    pick(&mut rt, ENG, &[Key::Down, Key::Down, Key::Enter]);
    answered(&mut rt, "read", |s| {
        let mut rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
        rows.any(|r| r.id == ENG && r.out_of_sight)
    });
    settle(&mut rt);
    assert_eq!(focused_key(&rt).as_deref(), Some(ENG));

    // Closed, the conversation leaves: the row after it takes the focus.
    filter(&mut rt, "manage-filter-all", Show::All);
    let before = rows(&rt);
    let at = before.iter().position(|r| r == DM).expect("the DM");
    let next = before.get(at + 1).unwrap_or(&before[at - 1]).clone();
    pick(&mut rt, DM, &[Key::Up, Key::Enter]);
    answered(&mut rt, "closed", |s| {
        let mut rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
        rows.all(|r| r.id != DM)
    });
    settle(&mut rt);
    assert_eq!(focused_key(&rt), Some(next));
}

/// The menu is left for another conversation and the message box: its row is held no longer.
#[test]
fn a_menu_left_for_the_message_box_lets_its_row_go() {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    // Somewhere for Cmd+[ to go back from.
    for id in ["CDEMOGEN", DM] {
        rt.click(id);
        answered(&mut rt, id, move |s| {
            s.view_state().selected.as_deref() == Some(id)
        });
        settle(&mut rt);
    }
    filter(&mut rt, "manage-filter-unreads", Show::Unreads);
    pick(&mut rt, ENG, &[]);
    press(&mut rt, Key::Command('['), Mods::CMD);
    settle(&mut rt);
    assert!(!has_key(&rt, "row-menu"), "the menu closed");
    rt.state.send(Command::MarkRead {
        channel: ENG.into(),
    });
    answered(&mut rt, "read", |s| {
        let mut rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
        rows.any(|r| r.id == ENG && r.out_of_sight)
    });
    settle(&mut rt);
    assert!(!has_key(&rt, ENG), "the row is gone");
}
