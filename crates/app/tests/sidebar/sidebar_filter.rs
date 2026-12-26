//! The sidebar's filters: the Manage and section menus, rows easing in and out, and the hold that
//! keeps a row drawn while the pointer is over the list or its menu is open (sidebar filters T4).

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Show, Status};
use std::sync::{PoisonError, RwLock};
use support::folds::{FRAME, HIDDEN, answered, biggest, ready};
use support::{has_key, info, press, settle, step, wait};

/// Reduce Motion is one global switch: the test that turns it on runs alone.
static MOTION: RwLock<()> = RwLock::new(());

/// Unread in Projects, not open.
const ENG: &str = "CDEMOENG";
/// Read, in Projects.
const DSN: &str = HIDDEN;
/// A DM, read.
const DM: &str = "DDEMO2";
/// A group message nobody has written in for months.
const QUIET: &str = "GDEMOIDLE";
const PROJECTS_HEADER: &str = "section-header-LDEMOPROJ";

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
}

/// The pointer over the message area.
fn pointer_away(rt: &mut Runtime<State>) {
    rt.pointer_move(700.0, 400.0);
    step(rt, FRAME);
}

/// The pointer over the sidebar list, on row or header `key`.
fn pointer_on(rt: &mut Runtime<State>, key: &str) {
    support::hover(rt, key);
    step(rt, FRAME);
}

/// Opens the Manage menu and picks `item` of it, or of its submenu `sub`.
fn manage(rt: &mut Runtime<State>, sub: Option<&str>, item: &str) {
    rt.click("sidebar-manage");
    settle(rt);
    if let Some(sub) = sub {
        support::hover(rt, sub);
        settle(rt);
    }
    rt.click(item);
    rt.frame(FRAME);
}

fn show_all_sidebar(rt: &mut Runtime<State>, key: &str, want: Show) {
    manage(rt, Some("manage-filter"), key);
    answered(rt, key, |s| s.view_state().show == want);
    settle(rt);
}

fn unreads_only(rt: &mut Runtime<State>) {
    show_all_sidebar(rt, "manage-filter-unreads", Show::Unreads);
}

fn out_of_sight(s: &State, id: &str) -> bool {
    let v = s.view_state();
    let mut rows = v.sections.iter().flat_map(|s| &s.rows);
    rows.any(|r| r.id == id && r.out_of_sight)
}

/// Marks `ENG` read from its row menu; `then` moves the pointer before core's answer is taken.
fn read_eng(rt: &mut Runtime<State>, then: impl Fn(&mut Runtime<State>)) {
    right_click(rt, ENG);
    rt.click("row-menu-read");
    rt.frame(FRAME);
    then(rt);
    answered(rt, "read", |s| out_of_sight(s, ENG));
}

/// The height of row `id`'s fold.
fn height(rt: &Runtime<State>, id: &str) -> f32 {
    let section = if id == DM || id == QUIET {
        "LDEMODMS"
    } else {
        "LDEMOPROJ"
    };
    info(rt, &format!("fold-row-{section}-{id}")).map_or(0.0, |e| e.rect[3])
}

/// Row `id` eases from nothing to whole.
fn assert_folds_in(rt: &mut Runtime<State>, id: &str) {
    let f = heights(rt, id, 30);
    assert!(
        f.iter().any(|h| *h > 2.0 && *h < 26.0),
        "it eases in: {f:?}"
    );
    assert!(f[29] > 27.0, "{f:?}");
}

/// As if `ids` had no row at all before core's next view.
fn without(rt: &mut Runtime<State>, ids: &[&str]) {
    rt.state.edit_view(|v| {
        for s in &mut v.sections {
            s.rows.retain(|r| !ids.contains(&&*r.id));
        }
    });
    rt.invalidate();
    settle(rt);
}

fn heights(rt: &mut Runtime<State>, id: &str, n: usize) -> Vec<f32> {
    (0..n)
        .map(|_| {
            step(rt, FRAME);
            height(rt, id)
        })
        .collect()
}

/// Row `id` eases from drawn to gone.
fn assert_folds_away(rt: &mut Runtime<State>, id: &str) {
    let f = heights(rt, id, 30);
    assert!(
        f.iter().any(|h| *h > 2.0 && *h < 26.0),
        "it eases out: {f:?}"
    );
    assert!(biggest(28.0, &f) < 28.0 * 0.6, "a jump: {f:?}");
    settle(rt);
    assert!(!has_key(rt, id), "{id} is gone");
}

/// As if row `id` were in sight, or not, before core's next view.
fn pretend(rt: &mut Runtime<State>, id: &str, hidden: bool) {
    rt.state.edit_view(|v| {
        let rows = v.sections.iter_mut().flat_map(|s| &mut s.rows);
        for r in rows.filter(|r| r.id == id) {
            r.out_of_sight = hidden;
        }
    });
    rt.invalidate();
    settle(rt);
}

/// A wake-up with nothing new from core: what `pretend` changed is undone, as by a change.
fn wake(rt: &mut Runtime<State>) {
    rt.update(|s, tx| {
        tx.instant();
        s.wake_refresh(tx, false)
    });
    rt.frame(0.0);
}

fn two_workspaces() -> Runtime<State> {
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = support::launch(state, true);
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt
}

#[test]
fn a_read_row_stays_under_the_pointer_and_folds_when_it_leaves() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    unreads_only(&mut rt);
    read_eng(&mut rt, |rt| pointer_on(rt, PROJECTS_HEADER));
    settle(&mut rt);
    assert!(has_key(&rt, ENG), "held under the pointer");
    assert!(height(&rt, ENG) > 27.0);
    pointer_away(&mut rt);
    assert_folds_away(&mut rt, ENG);
}

/// The header's "Manage my sidebar" is on the way to its menu: rows stay until the pointer
/// leaves the whole sidebar column.
#[test]
fn a_read_row_stays_while_the_pointer_is_on_the_sidebar_header() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    unreads_only(&mut rt);
    read_eng(&mut rt, |rt| pointer_on(rt, PROJECTS_HEADER));
    settle(&mut rt);
    pointer_on(&mut rt, "sidebar-manage");
    settle(&mut rt);
    assert!(height(&rt, ENG) > 27.0, "held on the header");
    pointer_away(&mut rt);
    assert_folds_away(&mut rt, ENG);
}

#[test]
fn a_read_row_folds_at_once_without_the_pointer() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    unreads_only(&mut rt);
    read_eng(&mut rt, pointer_away);
    assert_folds_away(&mut rt, ENG);
}

#[test]
fn a_filter_choice_applies_at_once_with_the_pointer_there() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    unreads_only(&mut rt);
    read_eng(&mut rt, |rt| pointer_on(rt, PROJECTS_HEADER));
    settle(&mut rt);
    assert!(has_key(&rt, ENG));
    right_click(&mut rt, PROJECTS_HEADER);
    support::hover(&mut rt, "section-menu-filter");
    settle(&mut rt);
    rt.click("section-menu-filter-mentions");
    rt.frame(FRAME);
    pointer_on(&mut rt, PROJECTS_HEADER);
    answered(&mut rt, "the section's filter", |s| {
        let v = s.view_state();
        v.sections
            .iter()
            .any(|x| x.effective_show == Show::Mentions)
    });
    assert_folds_away(&mut rt, ENG);
    // And back to all: every row is there again, the pointer still on the list.
    right_click(&mut rt, PROJECTS_HEADER);
    support::hover(&mut rt, "section-menu-filter");
    settle(&mut rt);
    rt.click("section-menu-filter-all");
    rt.frame(FRAME);
    pointer_on(&mut rt, PROJECTS_HEADER);
    answered(&mut rt, "all", |s| !out_of_sight(s, ENG));
    settle(&mut rt);
    assert!(height(&rt, ENG) > 27.0 && height(&rt, DSN) > 27.0);
}

#[test]
fn the_open_conversation_stays_and_leaves_after_moving_on() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    rt.click(DSN);
    answered(&mut rt, "open", |s| {
        s.view_state().selected.as_deref() == Some(DSN)
    });
    unreads_only(&mut rt);
    assert!(height(&rt, DSN) > 27.0, "the open one shows");
    rt.click(ENG);
    rt.frame(FRAME);
    pointer_on(&mut rt, PROJECTS_HEADER);
    answered(&mut rt, "another", |s| {
        s.view_state().selected.as_deref() == Some(ENG)
    });
    settle(&mut rt);
    assert!(height(&rt, DSN) > 27.0, "held under the pointer");
    pointer_away(&mut rt);
    assert_folds_away(&mut rt, DSN);
}

#[test]
fn active_only_folds_quiet_rows_away_and_keeps_the_open_one() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    pointer_away(&mut rt);
    show_all_sidebar(&mut rt, "manage-filter-active", Show::Active);
    assert!(!has_key(&rt, QUIET));
    for kept in ["GDEMODRAFT", "GDEMONEW", "CDEMOGEN", DM, DSN] {
        assert!(has_key(&rt, kept), "{kept}");
    }
    // It folds rows away as the other filters do.
    show_all_sidebar(&mut rt, "manage-filter-all", Show::All);
    manage(&mut rt, Some("manage-filter"), "manage-filter-active");
    answered(&mut rt, "active", |s| out_of_sight(s, QUIET));
    assert_folds_away(&mut rt, QUIET);
    // Open, it stays; it goes once another conversation opens.
    show_all_sidebar(&mut rt, "manage-filter-all", Show::All);
    // The last rows of the list.
    let max = rt.scroll_max_f64("sidebar-rows").unwrap().1;
    rt.update(|_, tx| tx.scroll_to_instant("sidebar-rows", 0.0, max as f32));
    settle(&mut rt);
    rt.click(QUIET);
    answered(&mut rt, "open", |s| {
        s.view_state().selected.as_deref() == Some(QUIET)
    });
    show_all_sidebar(&mut rt, "manage-filter-active", Show::Active);
    assert!(height(&rt, QUIET) > 27.0, "the open one shows");
    rt.click(DSN);
    rt.frame(FRAME);
    pointer_away(&mut rt);
    answered(&mut rt, "another", |s| {
        s.view_state().selected.as_deref() == Some(DSN)
    });
    assert_folds_away(&mut rt, QUIET);
}

#[test]
fn a_section_set_to_active_only_says_so() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    right_click(&mut rt, "section-header-LDEMODMS");
    support::hover(&mut rt, "section-menu-filter");
    settle(&mut rt);
    rt.click("section-menu-filter-active");
    rt.frame(FRAME);
    pointer_away(&mut rt);
    answered(&mut rt, "the section's filter", |s| out_of_sight(s, QUIET));
    settle(&mut rt);
    let label = info(&rt, "section-header-LDEMODMS").unwrap().label;
    assert_eq!(label.as_deref(), Some("Direct messages, active only"));
    assert!(!has_key(&rt, QUIET));
}

#[test]
fn a_new_mention_folds_its_row_in() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    show_all_sidebar(&mut rt, "manage-filter-mentions", Show::Mentions);
    pointer_away(&mut rt);
    let v = rt.state.view_state();
    let rows = v.sections.iter().find(|s| s.id == "LDEMOPROJ").unwrap();
    let id = rows.rows.iter().find(|r| !r.out_of_sight).map(|r| &r.id);
    let id = id.expect("a mention in Projects").clone();
    pretend(&mut rt, &id, true);
    assert!(!has_key(&rt, &id));
    wake(&mut rt);
    assert_folds_in(&mut rt, &id);
}

#[test]
fn the_manage_menu_is_reachable_when_nothing_matches() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    show_all_sidebar(&mut rt, "manage-filter-mentions", Show::Mentions);
    let v = rt.state.view_state();
    let empty = v
        .sections
        .iter()
        .find(|s| !s.rows.is_empty() && s.rows.iter().all(|r| r.out_of_sight));
    let empty = empty.expect("a section where nothing matches").clone();
    assert!(has_key(&rt, &format!("section-header-{}", empty.id)));
    assert!(empty.rows.iter().all(|r| !has_key(&rt, &r.id)));
    show_all_sidebar(&mut rt, "manage-filter-all", Show::All);
    assert!(empty.rows.iter().all(|r| has_key(&rt, &r.id)));
}

#[test]
fn no_fold_on_first_load() {
    let _motion = MOTION.write().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    unreads_only(&mut rt);
    pointer_away(&mut rt);
    assert!(!has_key(&rt, DSN), "hidden");
    // What the cache showed, then the first sync.
    rt.state.edit_view(|v| v.status = Status::Loading);
    pretend(&mut rt, DSN, false);
    assert!(has_key(&rt, DSN));
    wake(&mut rt);
    assert!(!has_key(&rt, DSN), "lands at once");

    // Reduce Motion: the same.
    pretend(&mut rt, DSN, false);
    rt.set_system_reduced_motion(true);
    rt.invalidate();
    rt.frame(FRAME);
    wake(&mut rt);
    assert!(!has_key(&rt, DSN), "lands at once");
    without(&mut rt, &[DM]);
    show_all_sidebar(&mut rt, "manage-filter-all", Show::All);
    without(&mut rt, &[DM]);
    wake(&mut rt);
    assert!(height(&rt, DM) > 27.0, "a row that comes back too");
    rt.set_system_reduced_motion(false);
    rt.frame(FRAME);

    // A workspace switch drops what is held, and lands whole.
    let mut rt = two_workspaces();
    unreads_only(&mut rt);
    read_eng(&mut rt, |rt| pointer_on(rt, PROJECTS_HEADER));
    settle(&mut rt);
    assert!(has_key(&rt, ENG), "held");
    rt.click("workspace-tile-TDEMO2");
    settle(&mut rt);
    rt.click("workspace-tile-TDEMO");
    rt.frame(0.0);
    pointer_on(&mut rt, PROJECTS_HEADER);
    assert!(!has_key(&rt, ENG), "the hold is gone");
}

#[test]
fn menu_open_holds_the_row() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    unreads_only(&mut rt);
    right_click(&mut rt, ENG);
    pointer_away(&mut rt);
    pretend(&mut rt, DSN, false);
    wake(&mut rt);
    settle(&mut rt);
    assert!(has_key(&rt, "row-menu-star"), "the menu is open");
    assert!(height(&rt, DSN) > 27.0, "held for the menu");
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_folds_away(&mut rt, DSN);
}

/// Rows read while the Manage menu is open stay until it closes, as for a row's own menu.
#[test]
fn the_manage_menu_holds_the_row() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    unreads_only(&mut rt);
    rt.click("sidebar-manage");
    pointer_away(&mut rt);
    pretend(&mut rt, DSN, false);
    wake(&mut rt);
    settle(&mut rt);
    assert!(has_key(&rt, "manage-filter"), "the menu is open");
    assert!(height(&rt, DSN) > 27.0, "held for the menu");
    press(&mut rt, Key::Escape, Mods::NONE);
    assert_folds_away(&mut rt, DSN);
}

#[test]
fn a_closed_conversation_folds_out_and_back_in() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    let has_row = |s: &State| {
        let v = s.view_state();
        v.sections.iter().flat_map(|s| &s.rows).any(|r| r.id == DM)
    };
    right_click(&mut rt, DM);
    rt.click("row-menu-close");
    rt.frame(FRAME);
    pointer_away(&mut rt);
    answered(&mut rt, "closed", |s| !has_row(s));
    step(&mut rt, FRAME);
    assert!(has_key(&rt, DM), "still leaving");
    let r = info(&rt, DM).unwrap().rect;
    rt.secondary_down(r[0] + 40.0, r[1] + 4.0);
    rt.secondary_up(r[0] + 40.0, r[1] + 4.0);
    rt.frame(0.0);
    assert!(!has_key(&rt, "row-menu-close"), "it takes no input");
    assert_folds_away(&mut rt, DM);

    // Core has the other row; the view did not.
    without(&mut rt, &[DSN]);
    assert!(!has_key(&rt, DSN));
    wake(&mut rt);
    assert_folds_in(&mut rt, DSN);
    // Several at once: a sync, not one conversation.
    without(&mut rt, &[DSN, ENG]);
    wake(&mut rt);
    assert!(height(&rt, DSN) > 27.0 && height(&rt, ENG) > 27.0);
}

/// Its place counts the rows a filter hides above it.
#[test]
fn a_leaving_row_keeps_its_place_under_a_filter() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    const LEAVING: &str = "CLEAVING";
    let mut rt = ready();
    unreads_only(&mut rt);
    pointer_away(&mut rt);
    // Projects as a hidden row, the one core does not have, then ENG.
    rt.state.edit_view(|v| {
        let projects = v.sections.iter_mut().find(|s| s.id == "LDEMOPROJ");
        let rows = &mut projects.unwrap().rows;
        let hidden = rows.iter().position(|r| r.id == DSN).unwrap();
        let hidden = rows.remove(hidden);
        assert!(hidden.out_of_sight);
        let eng = rows.iter().position(|r| r.id == ENG).unwrap();
        let mut leaving = rows[eng].clone();
        leaving.id = LEAVING.into();
        rows.insert(eng, leaving);
        rows.insert(eng, hidden);
    });
    rt.invalidate();
    settle(&mut rt);
    let top = |rt: &Runtime<State>, id: &str| info(rt, id).unwrap().rect[1];
    let before = top(&rt, LEAVING);
    assert!(before < top(&rt, ENG));
    wake(&mut rt);
    for _ in 0..4 {
        step(&mut rt, FRAME);
        assert!((top(&rt, LEAVING) - before).abs() < 1.0, "it moved");
        assert!(before < top(&rt, ENG), "ENG went above it");
    }
    settle(&mut rt);
    assert!(!has_key(&rt, LEAVING));
}
