//! The DMs and Activity lists' hold: a row read while the pointer is over the list or the
//! keyboard cursor is on it stays, then folds away; a changed choice applies at once.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{ActivityKind, Command, SectionKind, SideChoice, ViewStatus, VipCommand};
use support::folds::{FRAME, answered};
use support::{
    click, demo_runtime_keys, has_key, hover, info, pointer_away, press, settle, step, type_text,
    wait,
};

const CMD_SHIFT: Mods = Mods {
    cmd: true,
    shift: true,
    ..Mods::NONE
};

/// An unread DM of the demo, not open.
const DM: &str = "DDEMO1";

fn open(key: char, what: &str, loaded: fn(&State) -> bool) -> Runtime<State> {
    open_in(demo_runtime_keys(), key, what, loaded)
}

fn open_in(
    mut rt: Runtime<State>,
    key: char,
    what: &str,
    loaded: fn(&State) -> bool,
) -> Runtime<State> {
    press(&mut rt, Key::Command(key), CMD_SHIFT);
    wait(&mut rt, what, loaded);
    rt
}

fn dms() -> Runtime<State> {
    dms_in(demo_runtime_keys())
}

/// The DMs list of `rt`'s app, unread ones only.
fn dms_in(rt: Runtime<State>) -> Runtime<State> {
    let mut rt = open_in(rt, 'k', "dms", |s| {
        let side = s.view_state().side.as_ref();
        side.is_some_and(|d| d.state == ViewStatus::Ready && !d.dms().is_empty())
    });
    choose(&mut rt, SideChoice::DmsUnreads(true));
    rt
}

fn activity() -> Runtime<State> {
    let mut rt = open('m', "activity", |s| {
        let side = s.view_state().side.as_ref();
        side.and_then(|d| d.activity())
            .is_some_and(|a| !a.items.is_empty())
    });
    pointer_away(&mut rt);
    choose(&mut rt, SideChoice::ActivityUnreads(true));
    rt
}

fn chosen(s: &State, c: SideChoice) -> bool {
    let Some(d) = s.view_state().side.as_ref() else {
        return false;
    };
    match c {
        SideChoice::DmsUnreads(on) => d.dm_list().is_some_and(|l| l.unreads == on),
        SideChoice::ActivityUnreads(on) => d.activity().is_some_and(|l| l.unreads == on),
        SideChoice::ActivityKind { kind, on } => {
            d.activity().is_some_and(|l| l.kinds.has(kind) == on)
        }
        SideChoice::ActivityVipOnly(on) => d.activity().is_some_and(|l| l.vip_only == on),
        // Not a side list's.
        SideChoice::UnreadSort(_) | SideChoice::UnreadFilter(_) => false,
    }
}

fn choose(rt: &mut Runtime<State>, c: SideChoice) {
    rt.state.send(Command::SetSideChoice(c));
    answered(rt, "the choice", move |s| chosen(s, c));
    settle(rt);
}

/// The Activity items in sight, as keys.
fn unread_items(rt: &Runtime<State>) -> Vec<String> {
    let d = rt.state.view_state().side.clone().unwrap();
    let items = d.activity().unwrap().items.iter();
    items.filter(|i| i.unread).map(|i| i.key.clone()).collect()
}

/// The pointer on the side column's header.
fn pointer_on_list(rt: &mut Runtime<State>) {
    support::hover(rt, "side-header");
    step(rt, FRAME);
}

fn read_dm(rt: &mut Runtime<State>) {
    rt.state.send(Command::MarkRead { channel: DM.into() });
    answered(rt, "read", |s| {
        let d = s.view_state().side.clone().unwrap();
        d.dms().iter().any(|r| r.id == DM && r.out_of_sight)
    });
    settle(rt);
}

/// Waits for item `key` to be read, and so left out by the Unreads switch.
fn taken_as_read(rt: &mut Runtime<State>, key: &str) {
    let key = key.to_string();
    answered(rt, "read", move |s| {
        let d = s.view_state().side.clone().unwrap();
        let mut items = d.activity().unwrap().items.iter();
        items.any(|i| i.key == key && i.out_of_sight)
    });
    settle(rt);
}

/// The height of the fold keyed `key`.
fn height(rt: &Runtime<State>, key: &str) -> f32 {
    info(rt, key).map_or(0.0, |e| e.rect[3])
}

/// Fold `key` eases from drawn to gone, and its row `row` with it.
fn assert_folds_away(rt: &mut Runtime<State>, key: &str, row: &str) {
    let whole = height(rt, key);
    let f: Vec<f32> = (0..30)
        .map(|_| {
            step(rt, FRAME);
            height(rt, key)
        })
        .collect();
    assert!(
        f.iter().any(|h| *h > 2.0 && *h < whole - 4.0),
        "it eases out: {f:?}"
    );
    settle(rt);
    assert!(!has_key(rt, row), "{row} is gone");
}

/// The conversations in "VIP unreads".
fn vip_rows(s: &State) -> Vec<String> {
    (s.view_state().sections.iter())
        .filter(|x| x.kind == SectionKind::Vip)
        .flat_map(|x| x.rows.iter().map(|r| r.id.clone()))
        .collect()
}

#[test]
fn a_vip_row_read_under_the_pointer_stays_until_it_leaves() {
    let mut rt = demo_runtime_keys();
    support::wait_synced(&mut rt);
    let held = |rt: &Runtime<State>| rt.state.sent_held().last().copied();
    rt.state.send(Command::Vip(VipCommand::Set {
        user: "UDEMO1".into(),
        vip: true,
    }));
    wait(&mut rt, "the section", |s| vip_rows(s) == [DM]);
    let header = "section-header-vip_unreads";
    let title = info(&rt, header).expect("its header");
    assert!(!title.focusable, "no control");
    click(&mut rt, header);
    rt.secondary_down(title.rect[0] + 20.0, title.rect[1] + 10.0);
    rt.secondary_up(title.rect[0] + 20.0, title.rect[1] + 10.0);
    settle(&mut rt);
    assert!(!has_key(&rt, "section-menu"), "no menu");
    assert!(has_key(&rt, DM), "no fold");

    hover(&mut rt, DM);
    assert_eq!(held(&rt), Some(true));
    rt.state.send(Command::MarkRead { channel: DM.into() });
    wait(&mut rt, "read", |s| {
        let mut rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
        rows.any(|r| r.id == DM && !r.unread && r.mentions == 0)
    });
    assert_eq!(vip_rows(&rt.state), [DM], "held under the pointer");
    pointer_away(&mut rt);
    assert_eq!(held(&rt), Some(false));
    wait(&mut rt, "released", |s| vip_rows(s).is_empty());
    assert!(!has_key(&rt, header), "the empty section is gone");
    assert!(has_key(&rt, DM), "the row is back in its section");
}

#[test]
fn a_workspace_switch_releases_the_sidebar() {
    let demo = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = support::launch(demo, true);
    rt.state.record_commands();
    support::wait_synced(&mut rt);
    hover(&mut rt, DM);
    press(&mut rt, Key::Command('2'), support::primary());
    settle(&mut rt);
    // The old one is released, then the new one is told of the pointer.
    assert_eq!(rt.state.sent_held(), [true, false, true]);
}

#[test]
fn a_dm_read_under_the_pointer_stays_and_folds_when_it_leaves() {
    let mut rt = dms();
    let (row, fold) = (format!("dm-row-{DM}"), format!("fold-row-side-dms-{DM}"));
    pointer_on_list(&mut rt);
    read_dm(&mut rt);
    assert!(has_key(&rt, &row), "held under the pointer");
    assert!(height(&rt, &fold) > 27.0);
    pointer_away(&mut rt);
    assert_folds_away(&mut rt, &fold, &row);
}

#[test]
fn an_item_read_under_the_keyboard_cursor_stays_until_the_cursor_leaves() {
    let mut rt = activity();
    let unread = unread_items(&rt);
    let key = unread[0].clone();
    let (row, fold) = (
        format!("activity-item-{key}"),
        format!("fold-row-side-activity-{key}"),
    );
    press(&mut rt, Key::Text("r".into()), Mods::NONE);
    taken_as_read(&mut rt, &key);
    assert!(has_key(&rt, &row), "held under the cursor");
    press(&mut rt, Key::Down, Mods::NONE);
    assert_folds_away(&mut rt, &fold, &row);
}

/// Home and End are the list's own, so the focus moves without the view's keys.
#[test]
fn an_item_read_under_a_focused_row_stays_until_the_focus_leaves() {
    let mut rt = activity();
    let unread = unread_items(&rt);
    let (first, key) = (&unread[0], &unread[1]);
    let (row, fold) = (
        format!("activity-item-{key}"),
        format!("fold-row-side-activity-{key}"),
    );
    let target = row.clone();
    rt.update(move |_, tx| tx.focus(target, true));
    step(&mut rt, FRAME);
    press(&mut rt, Key::Text("r".into()), Mods::NONE);
    taken_as_read(&mut rt, key);
    assert!(has_key(&rt, &row), "held under the focus");
    press(&mut rt, Key::Home, Mods::NONE);
    let first = format!("activity-item-{first}");
    assert_eq!(support::focused_key(&rt), Some(first), "the focus moved on");
    assert_folds_away(&mut rt, &fold, &row);
}

#[test]
fn a_changed_choice_applies_at_once() {
    let mut rt = activity();
    let key = unread_items(&rt)[0].clone();
    let row = format!("activity-item-{key}");
    pointer_on_list(&mut rt);
    rt.state.send(Command::ActivityMarkRead {
        key: key.clone(),
        read: true,
    });
    taken_as_read(&mut rt, &key);
    assert!(has_key(&rt, &row), "held under the pointer");
    // Another kind than the held item's, so only the hold's end takes its row.
    let d = rt.state.view_state().side.clone().unwrap();
    let held = d.activity().unwrap().items.iter().find(|i| i.key == key);
    let other = ActivityKind::ALL
        .into_iter()
        .find(|k| Some(*k) != held.map(|i| i.kind))
        .unwrap();
    let off = SideChoice::ActivityKind {
        kind: other,
        on: false,
    };
    rt.state.send(Command::SetSideChoice(off));
    answered(&mut rt, "the choice", move |s| chosen(s, off));
    assert!(!has_key(&rt, &row), "gone in the same frame");
}

#[test]
fn the_cursor_skips_hidden_rows() {
    let mut rt = activity();
    // The second unread item becomes the first one in sight.
    let unread = unread_items(&rt);
    let (first, second) = (unread[0].clone(), unread[1].clone());
    pointer_away(&mut rt);
    rt.state.send(Command::ActivityMarkRead {
        key: first.clone(),
        read: true,
    });
    taken_as_read(&mut rt, &first);
    rt.state.record_commands();
    press(&mut rt, Key::Enter, Mods::NONE);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::OpenActivityItem { key: second }]
    );
}

#[test]
fn reopening_the_list_lets_the_cursors_row_go() {
    let mut rt = activity();
    let key = unread_items(&rt)[0].clone();
    let row = format!("activity-item-{key}");
    press(&mut rt, Key::Text("r".into()), Mods::NONE);
    taken_as_read(&mut rt, &key);
    assert!(has_key(&rt, &row), "held under the cursor");
    press(&mut rt, Key::Command('m'), CMD_SHIFT);
    settle(&mut rt);
    assert!(!has_key(&rt, &row), "the cursor is gone, so is its row");
}

#[test]
fn a_workspace_switch_clears_the_query_and_the_held_rows() {
    // The demo with its second workspace.
    let demo = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = dms_in(support::launch(demo, true));
    let row = format!("dm-row-{DM}");
    pointer_on_list(&mut rt);
    read_dm(&mut rt);
    let d = rt.state.view_state().side.clone().unwrap();
    let name = d.dms().iter().find(|r| r.id == DM).unwrap().name.clone();
    click(&mut rt, "dm-find");
    type_text(&mut rt, &name);
    settle(&mut rt);
    press(&mut rt, Key::Command('2'), Mods::CMD);
    settle(&mut rt);
    assert_eq!(rt.state.workspace_teams().1, 1);
    press(&mut rt, Key::Command('1'), Mods::CMD);
    wait(&mut rt, "dms again", |s| s.view_state().side.is_some());
    settle(&mut rt);
    assert!(!has_key(&rt, "dm-find-clear"), "the query is gone");
    assert!(!has_key(&rt, &row), "the hold is gone");
}
