//! Dragging in the sidebar: a row onto a section, a section header to another place. What the
//! drop sends, what is marked meanwhile, what cancels it, and how the result moves.

use crate::support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::arrange::Side;
use slack_core::{BookmarkCommand, Command};
use std::sync::{PoisonError, RwLock};
use support::folds::{
    FRAME, HEADER, HIDDEN, NEXT, PROJECTS, answered, answered_with, biggest, collapsed, press,
    ready, rect,
};
use support::{demo_state, has_key, info, pointer_away, settle, step, wait};

/// Reduce Motion is one global switch: the test that turns it on runs alone.
static MOTION: RwLock<()> = RwLock::new(());

const STARRED: &str = "LDEMOSTAR";
const CHANNELS: &str = "LDEMOCHAN";
const DMS: &str = "LDEMODMS";
/// A starred channel and a starred DM.
const STARRED_ROW: &str = "CDEMOFIRE";
const STARRED_DM: &str = "DDEMO1";
const ROW_MARK: &str = "drop-section";
const LINE: &str = "drop-line";

fn header(id: &str) -> String {
    format!("section-header-{id}")
}

/// The middle of element `key`.
fn middle(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let r = rect(rt, key);
    (r[0] + 60.0, r[1] + r[3] / 2.0)
}

/// Presses `key` and drags it to `to`, without letting go.
fn drag(rt: &mut Runtime<State>, key: &str, to: (f32, f32)) {
    let from = middle(rt, key);
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.pointer_move(from.0 + 6.0, from.1 + 6.0);
    rt.frame(FRAME);
    rt.pointer_move(to.0, to.1);
    rt.frame(FRAME);
}

fn drop_at(rt: &mut Runtime<State>, to: (f32, f32)) {
    rt.pointer_up(to.0, to.1);
    rt.frame(0.0);
}

/// Drags `key` onto the header of `section` and lets go there.
fn drag_onto(rt: &mut Runtime<State>, key: &str, section: &str) {
    let to = middle(rt, &header(section));
    drag(rt, key, to);
    assert!(has_key(rt, ROW_MARK), "{section} is marked for {key}");
    drop_at(rt, to);
}

/// In the lower or upper half of `section` with its rows.
fn half(rt: &Runtime<State>, section: &str, side: Side) -> (f32, f32) {
    let r = rect(rt, &format!("section-TDEMO-{section}"));
    let y = match side {
        Side::Before => r[1] + r[3] * 0.25,
        Side::After => r[1] + r[3] * 0.75,
    };
    (r[0] + 60.0, y)
}

fn order(s: &State) -> Vec<String> {
    let sections = s.view_state().sections.iter();
    sections.map(|s| s.id.clone()).collect()
}

fn at(s: &State, id: &str) -> Option<String> {
    let v = s.view_state();
    let mut sections = v.sections.iter();
    let sec = sections.find(|s| s.rows.iter().any(|r| r.id == id))?;
    Some(sec.id.clone())
}

fn is_in(id: &str, section: &str) -> impl Fn(&State) -> bool {
    move |s| at(s, id).as_deref() == Some(section)
}

fn last(rt: &Runtime<State>) -> Option<Command> {
    rt.state.sent_commands().last().cloned()
}

fn section_move(section: &str, anchor: &str, side: Side) -> Command {
    Command::MoveSection {
        section: section.into(),
        anchor: anchor.into(),
        side,
    }
}

fn moves(rt: &Runtime<State>) -> usize {
    support::count(rt, |c| {
        matches!(
            c,
            Command::MoveSection { .. }
                | Command::MoveToSection { .. }
                | Command::MoveHome { .. }
                | Command::SetStarred { .. }
        )
    })
}

#[test]
fn a_moved_section_glides_with_those_it_passes() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    let heads = [HEADER, NEXT];
    let from = heads.map(|k| rect(&rt, k)[1]);
    let to = half(&rt, CHANNELS, Side::After);
    drag(&mut rt, HEADER, to);
    drop_at(&mut rt, to);
    answered(&mut rt, "the new order", |s| {
        order(s)[1] == CHANNELS && order(s)[2] == PROJECTS
    });
    let start = heads.map(|k| rect(&rt, k)[1]);
    for i in 0..2 {
        assert!((start[i] - from[i]).abs() < 0.5, "{from:?} {start:?}");
    }
    let mut frames = Vec::new();
    for _ in 0..30 {
        step(&mut rt, FRAME);
        frames.push(heads.map(|k| rect(&rt, k)[1]));
    }
    let end = frames[29];
    assert!(end[0] > from[0] + 20.0, "Projects goes down: {frames:?}");
    assert!(end[1] < from[1] - 20.0, "Channels comes up: {frames:?}");
    for i in 0..2 {
        let ys: Vec<f32> = frames.iter().map(|f| f[i]).collect();
        let by = (end[i] - from[i]).abs();
        assert!(biggest(from[i], &ys) < by * 0.6, "a jump: {ys:?}");
        assert!((ys[7] - end[i]).abs() > 0.5, "over MEDIUM: {ys:?}");
        assert!((ys[16] - end[i]).abs() < 0.5, "done after 250 ms: {ys:?}");
    }
    // Its rows went with it.
    assert!(rect(&rt, "CDEMOENG")[1] > rect(&rt, HEADER)[1]);
    settle(&mut rt);
    assert!((rect(&rt, HEADER)[1] - end[0]).abs() < 0.5);
}

#[test]
fn a_moved_section_and_a_moved_row_are_there_at_once_with_reduce_motion() {
    let _motion = MOTION.write().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    let to = half(&rt, CHANNELS, Side::After);
    drag(&mut rt, HEADER, to);
    drop_at(&mut rt, to);
    answered(&mut rt, "the new order", |s| order(s)[1] == CHANNELS);
    let there = rect(&rt, HEADER)[1];
    settle(&mut rt);
    assert!((rect(&rt, HEADER)[1] - there).abs() < 0.5, "no glide");

    drag_onto(&mut rt, STARRED_ROW, PROJECTS);
    answered(&mut rt, "the move", is_in(STARRED_ROW, PROJECTS));
    let there = [rect(&rt, STARRED_ROW), rect(&rt, HEADER)];
    settle(&mut rt);
    assert_eq!(there, [rect(&rt, STARRED_ROW), rect(&rt, HEADER)]);
    rt.set_system_reduced_motion(false);
}

#[test]
fn a_row_drops_on_a_custom_section_starred_and_its_built_in_one() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    let channels = || vec![STARRED_ROW.to_string()];
    drag_onto(&mut rt, STARRED_ROW, PROJECTS);
    assert_eq!(
        last(&rt),
        Some(Command::MoveToSection {
            channels: channels(),
            section: PROJECTS.into()
        })
    );
    assert!(!has_key(&rt, ROW_MARK), "the mark goes with the drop");
    answered(&mut rt, "in Projects", is_in(STARRED_ROW, PROJECTS));
    settle(&mut rt);

    drag_onto(&mut rt, STARRED_ROW, STARRED);
    assert_eq!(
        last(&rt),
        Some(Command::SetStarred {
            channels: channels(),
            starred: true
        })
    );
    answered(&mut rt, "starred", is_in(STARRED_ROW, STARRED));
    settle(&mut rt);

    drag_onto(&mut rt, STARRED_ROW, CHANNELS);
    assert_eq!(
        last(&rt),
        Some(Command::MoveHome {
            channels: channels()
        })
    );
    answered(&mut rt, "home", is_in(STARRED_ROW, CHANNELS));
}

#[test]
fn a_section_that_does_not_take_the_row_is_not_marked() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    // A channel on Direct messages, a DM on Channels, a row on its own section.
    for (row, section) in [
        (STARRED_ROW, DMS),
        (STARRED_DM, CHANNELS),
        (STARRED_ROW, STARRED),
    ] {
        let to = middle(&rt, &header(section));
        drag(&mut rt, row, to);
        assert!(rt.is_app_dragging());
        assert!(!has_key(&rt, ROW_MARK), "{row} on {section}");
        drop_at(&mut rt, to);
        assert!(!rt.is_app_dragging());
    }
    assert_eq!(moves(&rt), 0, "{:?}", rt.state.sent_commands());
    // Nor while the sections cannot be written.
    rt.state.edit_view(|v| v.sections_editable = false);
    rt.invalidate();
    rt.frame(FRAME);
    let to = middle(&rt, HEADER);
    drag(&mut rt, STARRED_ROW, to);
    assert!(!rt.is_app_dragging());
    drop_at(&mut rt, to);
    assert_eq!(moves(&rt), 0);
}

#[test]
fn a_folded_section_takes_a_row_and_stays_folded() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    support::folds::click(&mut rt);
    settle(&mut rt);
    drag_onto(&mut rt, STARRED_ROW, PROJECTS);
    answered(&mut rt, "in Projects", is_in(STARRED_ROW, PROJECTS));
    assert!(collapsed(&rt, PROJECTS));
}

/// The line is before or after the middle of the hovered section, and only where the order
/// would change.
#[test]
fn a_header_goes_before_or_after_the_hovered_section() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    let down = half(&rt, CHANNELS, Side::Before);
    drag(&mut rt, HEADER, down);
    assert!(!has_key(&rt, LINE), "right above Channels it is already");
    let down = half(&rt, CHANNELS, Side::After);
    rt.pointer_move(down.0, down.1);
    rt.frame(FRAME);
    let line = rect(&rt, LINE);
    let next = rect(&rt, &format!("section-TDEMO-{DMS}"));
    assert!((line[1] - next[1]).abs() < 8.0, "{line:?} {next:?}");
    drop_at(&mut rt, down);
    assert_eq!(
        last(&rt),
        Some(section_move(PROJECTS, CHANNELS, Side::After))
    );
    answered(&mut rt, "below Channels", |s| order(s)[2] == PROJECTS);
    settle(&mut rt);

    let up = half(&rt, STARRED, Side::Before);
    drag(&mut rt, HEADER, up);
    assert!(has_key(&rt, LINE));
    drop_at(&mut rt, up);
    assert_eq!(
        last(&rt),
        Some(section_move(PROJECTS, STARRED, Side::Before))
    );
    answered(&mut rt, "first", |s| order(s)[0] == PROJECTS);
    settle(&mut rt);

    // On itself: nothing.
    let before = moves(&rt);
    let own = half(&rt, PROJECTS, Side::After);
    drag(&mut rt, HEADER, own);
    assert!(!has_key(&rt, LINE));
    drop_at(&mut rt, own);
    assert_eq!(moves(&rt), before);
}

#[test]
fn escape_a_drop_outside_and_a_switch_of_workspace_cancel() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    let mut rt = support::launch(state, true);
    rt.state.record_commands();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let was = collapsed(&rt, PROJECTS);
    let ended = |rt: &Runtime<State>, how: &str| {
        assert!(!rt.is_app_dragging(), "{how}");
        assert!(!has_key(rt, ROW_MARK) && !has_key(rt, LINE), "{how}");
        assert_eq!(moves(rt), 0, "{how}");
    };
    for key in [STARRED_ROW, HEADER] {
        let to = half(&rt, CHANNELS, Side::After);
        drag(&mut rt, key, to);
        assert!(has_key(&rt, ROW_MARK) || has_key(&rt, LINE), "{key}");
        support::press(&mut rt, Key::Escape, Mods::NONE);
        ended(&rt, "Escape");
        rt.pointer_up(to.0, to.1);
        rt.frame(FRAME);
        ended(&rt, "the release after it");

        let out = (700.0, 400.0);
        drag(&mut rt, key, to);
        rt.pointer_move(out.0, out.1);
        rt.frame(FRAME);
        assert!(!has_key(&rt, ROW_MARK) && !has_key(&rt, LINE), "outside");
        drop_at(&mut rt, out);
        ended(&rt, "outside");
    }
    assert_eq!(collapsed(&rt, PROJECTS), was, "no click after a drag");

    let to = half(&rt, CHANNELS, Side::After);
    drag(&mut rt, HEADER, to);
    support::press(&mut rt, Key::Command('2'), Mods::CMD);
    assert_eq!(rt.state.view_state().team_id, "TDEMO2");
    ended(&rt, "the other workspace");
    rt.pointer_up(to.0, to.1);
    rt.frame(FRAME);
    ended(&rt, "the release there");
}

#[test]
fn a_click_and_a_right_click_work_as_before() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    // A hand that shakes a little is no drag.
    let (x, y) = middle(&rt, "CDEMOENG");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x + 1.0, y + 1.0);
    rt.frame(FRAME);
    assert!(!rt.is_app_dragging());
    rt.pointer_up(x + 1.0, y + 1.0);
    answered(&mut rt, "opened", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOENG")
    });
    support::folds::click(&mut rt);
    settle(&mut rt);
    assert!(collapsed(&rt, PROJECTS));
    let (x, y) = middle(&rt, HEADER);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    assert!(has_key(&rt, "section-menu-rename"), "the header menu");
    assert_eq!(moves(&rt), 0);
}

/// Held near the bottom of a short window, the list scrolls by itself, and what comes under the
/// pointer is what the drop is for.
#[test]
fn the_list_scrolls_at_its_edge_under_a_still_pointer() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 400.0), env);
    rt.frame(0.0);
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let list = rect(&rt, "sidebar-rows");
    let to = (list[0] + 60.0, list[1] + list[3] - 4.0);
    let head = rect(&rt, &header(STARRED))[1];
    drag(&mut rt, &header(STARRED), to);
    for _ in 0..240 {
        step(&mut rt, FRAME);
    }
    let by = head - rect(&rt, &header(STARRED))[1];
    let max = rt.scroll_max_f64("sidebar-rows").unwrap().1 as f32;
    assert!(
        (by - max).abs() < 1.0 && max > 60.0,
        "scrolled {by} of {max}"
    );
    assert!(has_key(&rt, LINE));
    drop_at(&mut rt, to);
    let Some(Command::MoveSection {
        section, anchor, ..
    }) = last(&rt)
    else {
        panic!("{:?}", rt.state.sent_commands());
    };
    assert_eq!(section, STARRED);
    assert_eq!(Some(anchor), order(&rt.state).last().cloned());
}

/// The top of `key` over `n` frames.
fn tops(rt: &mut Runtime<State>, key: &str, n: usize) -> Vec<f32> {
    (0..n)
        .map(|_| {
            step(rt, FRAME);
            rect(rt, key)[1]
        })
        .collect()
}

/// A row that moves folds out where it was and in where it goes; the rows after both glide.
#[test]
fn a_moved_row_folds_out_and_in_and_a_refused_one_folds_back() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    let row = rect(&rt, STARRED_ROW)[3];
    let from = [HEADER, NEXT].map(|k| rect(&rt, k)[1]);
    drag_onto(&mut rt, STARRED_ROW, PROJECTS);
    answered(&mut rt, "in Projects", is_in(STARRED_ROW, PROJECTS));
    let out = format!("fold-row-{STARRED}-{STARRED_ROW}");
    let into = format!("fold-row-{PROJECTS}-{STARRED_ROW}");
    assert!((rect(&rt, HEADER)[1] - from[0]).abs() < 0.5, "a jump");
    let up = tops(&mut rt, HEADER, 4);
    assert!(rect(&rt, &out)[3] > 0.5 && rect(&rt, &into)[3] > 0.5);
    // What goes out and what comes in cancel out below both.
    assert!((rect(&rt, NEXT)[1] - from[1]).abs() < 1.0);
    let mut up = [up, tops(&mut rt, HEADER, 26)].concat();
    assert!((up[29] - (from[0] - row)).abs() < 0.5, "{from:?} {up:?}");
    assert!(biggest(from[0], &up) < row * 0.6, "a jump: {up:?}");
    settle(&mut rt);
    assert!(info(&rt, &out).is_none(), "gone from Starred");

    // Core puts a refused move back in a wake-up: the row was drawn as moved until then.
    pointer_away(&mut rt);
    let moved = rt.state.view_state().sections.clone();
    drag_onto(&mut rt, STARRED_ROW, STARRED);
    answered(&mut rt, "starred", is_in(STARRED_ROW, STARRED));
    settle(&mut rt);
    let whole = rect(&rt, HEADER)[1];
    rt.state.edit_view(|v| v.sections = moved.clone());
    rt.invalidate();
    settle(&mut rt);
    let start = rect(&rt, HEADER)[1];
    assert!((whole - start - row).abs() < 0.5);
    answered_with(&mut rt, "back", |_| {}, is_in(STARRED_ROW, STARRED));
    up = tops(&mut rt, HEADER, 30);
    assert!((up[29] - whole).abs() < 0.5, "{up:?}");
    assert!(biggest(start, &up) < row * 0.6, "a jump: {up:?}");
}

/// A row held in sight stays while something is dragged, also with the pointer off the sidebar.
#[test]
fn held_rows_last_through_a_drag() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    // Only unread rows show, and the open one.
    press(&mut rt, HIDDEN);
    answered(&mut rt, "opened", |s| {
        s.view_state().selected.as_deref() == Some(HIDDEN)
    });
    support::folds::click(&mut rt);
    settle(&mut rt);
    assert!(has_key(&rt, HIDDEN), "the open row of a folded section");
    press(&mut rt, STARRED_ROW);
    answered(&mut rt, "another opened", |s| {
        s.view_state().selected.as_deref() == Some(STARRED_ROW)
    });
    settle(&mut rt);
    assert!(has_key(&rt, HIDDEN), "held under the pointer");
    let out = (700.0, 400.0);
    drag(&mut rt, HEADER, out);
    settle(&mut rt);
    assert!(has_key(&rt, HIDDEN), "held by the drag");
    drop_at(&mut rt, out);
    settle(&mut rt);
    assert!(!has_key(&rt, HIDDEN), "let go with it");
}

fn ready_short() -> Runtime<State> {
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(demo_state(), ui::view, (1200.0, 400.0), env);
    rt.frame(0.0);
    support::wait_synced(&mut rt);
    rt
}

/// In a section taller than the list the place of the line can be scrolled out: the line then
/// lies at the edge of what shows.
#[test]
fn the_line_stays_in_sight_in_a_tall_section() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready_short();
    rt.state.edit_view(|v| {
        let projects = v.sections.iter_mut().find(|s| s.id == PROJECTS).unwrap();
        let row = projects.rows[0].clone();
        projects.rows.extend((0..60).map(|i| {
            let mut row = row.clone();
            row.id = format!("CTALL{i}");
            row
        }));
    });
    rt.invalidate();
    settle(&mut rt);
    let list = rect(&rt, "sidebar-rows");
    let mid = (list[0] + 60.0, list[1] + list[3] / 2.0);
    let tall = format!("section-TDEMO-{PROJECTS}");
    // Scrolls so that the pointer is `part` of the way down Projects, and nudges it.
    let scroll = |rt: &mut Runtime<State>, part: f32| {
        let r = rect(rt, &tall);
        let by = f64::from(r[1] + r[3] * part - mid.1);
        rt.update(|_, tx| tx.scroll_by_f64("sidebar-rows", None, Some(by)));
        rt.frame(FRAME);
        rt.pointer_move(mid.0 + 1.0, mid.1);
        rt.pointer_move(mid.0, mid.1);
        rt.frame(FRAME);
    };

    drag(&mut rt, &header(STARRED), mid);
    scroll(&mut rt, 0.6);
    let r = rect(&rt, &tall);
    assert!(r[1] < list[1] && r[1] + r[3] > list[1] + list[3], "{r:?}");
    let line = rect(&rt, LINE);
    let end = line[1] + line[3];
    let inside = list[1] + list[3] - end;
    assert!((0.0..4.0).contains(&inside), "{line:?} {list:?}");
    // With the real place in sight it is there again.
    let r = rect(&rt, &tall);
    scroll(&mut rt, 1.0 - 40.0 / r[3]);
    let (line, next) = (
        rect(&rt, LINE),
        rect(&rt, &format!("section-TDEMO-{CHANNELS}")),
    );
    assert!((line[1] - next[1]).abs() < 8.0, "{line:?} {next:?}");
    scroll(&mut rt, 0.6);
    drop_at(&mut rt, mid);
    assert_eq!(
        last(&rt),
        Some(section_move(STARRED, PROJECTS, Side::After))
    );

    // Above it: Channels, taken where its header shows.
    settle(&mut rt);
    let r = rect(&rt, &tall);
    scroll(&mut rt, 1.0 - 40.0 / r[3]);
    drag(&mut rt, NEXT, mid);
    scroll(&mut rt, 0.4);
    let line = rect(&rt, LINE);
    let inside = line[1] - list[1];
    assert!((0.0..4.0).contains(&inside), "{line:?} {list:?}");
    drop_at(&mut rt, mid);
    assert_eq!(
        last(&rt),
        Some(section_move(CHANNELS, PROJECTS, Side::Before))
    );
}

/// #general with its bookmarks bar.
fn bookmarks() -> Runtime<State> {
    let mut rt = ready();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the bookmarks", |s| {
        !s.view_state().bookmarks.is_empty()
    });
    rt
}

fn chips(s: &State) -> Vec<String> {
    let rows = s.view_state().bookmarks.iter();
    rows.map(|b| b.id.clone()).collect()
}

/// In the left or right half of chip `id`.
fn chip_half(rt: &Runtime<State>, id: &str, side: Side) -> (f32, f32) {
    let r = rect(rt, &format!("bookmark-{id}"));
    let x = match side {
        Side::Before => r[0] + r[2] * 0.25,
        Side::After => r[0] + r[2] * 0.75,
    };
    (x, r[1] + r[3] / 2.0)
}

fn drag_chip(rt: &mut Runtime<State>, id: &str, to: (f32, f32)) {
    let r = rect(rt, &format!("bookmark-{id}"));
    let from = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(from.0, from.1);
    rt.pointer_down(from.0, from.1);
    rt.pointer_move(from.0 + 6.0, from.1 + 6.0);
    rt.frame(FRAME);
    rt.pointer_move(to.0, to.1);
    rt.frame(FRAME);
}

#[test]
fn a_chip_lands_on_the_side_it_is_dropped_on_and_does_not_open() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = bookmarks();
    // Its own place: no line, and a drop sends nothing.
    let to = chip_half(&rt, "BkDemo1", Side::After);
    drag_chip(&mut rt, "BkDemo2", to);
    assert!(!has_key(&rt, LINE));
    drop_at(&mut rt, to);
    // Before the first chip, then back after it: the line stands on that side.
    for (side, anchor) in [(Side::Before, "BkDemo1"), (Side::After, "BkDemo1")] {
        let to = chip_half(&rt, anchor, side);
        drag_chip(&mut rt, "BkDemo2", to);
        let (line, chip) = (rect(&rt, LINE), rect(&rt, &format!("bookmark-{anchor}")));
        match side {
            Side::Before => assert!(line[0] + line[2] <= chip[0], "{line:?} {chip:?}"),
            Side::After => assert!(line[0] >= chip[0] + chip[2], "{line:?} {chip:?}"),
        }
        assert!(line[3] > line[2], "a vertical line: {line:?}");
        drop_at(&mut rt, to);
        let first = match side {
            Side::Before => "BkDemo2",
            Side::After => "BkDemo1",
        };
        wait(&mut rt, "the new order", |s| chips(s)[0] == first);
    }
    let sent: Vec<_> = (rt.state.sent_commands().iter())
        .filter(|c| matches!(c, Command::Bookmark(_)))
        .cloned()
        .collect();
    let to = |side| {
        Command::Bookmark(BookmarkCommand::Move {
            channel: "CDEMOGEN".into(),
            id: "BkDemo2".into(),
            anchor: "BkDemo1".into(),
            side,
        })
    };
    assert_eq!(sent, [to(Side::Before), to(Side::After)]);
    assert!(rt.take_url_requests().is_empty());
}

#[test]
fn without_an_order_no_chip_drags_and_the_move_items_do_nothing() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = bookmarks();
    rt.state.edit_view(|v| v.switches.bookmark_order = false);
    rt.invalidate();
    settle(&mut rt);
    let to = chip_half(&rt, "BkDemo1", Side::Before);
    drag_chip(&mut rt, "BkDemo2", to);
    assert!(!has_key(&rt, LINE));
    drop_at(&mut rt, to);
    pointer_away(&mut rt);
    let (x, y) = chip_half(&rt, "BkDemo2", Side::Before);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(&mut rt);
    for item in ["bookmark-left", "bookmark-right"] {
        assert!(has_key(&rt, item), "{item} shows");
        rt.click(item);
    }
    let writes = |c: &Command| matches!(c, Command::Bookmark(_));
    assert_eq!(support::count(&rt, writes), 0);
}
