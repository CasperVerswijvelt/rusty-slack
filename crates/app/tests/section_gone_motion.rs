//! A built-in section folds away when its last conversation leaves the list (closed, left), and
//! in with its first one.

mod support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use std::sync::{PoisonError, RwLock};
use support::folds::{FRAME, answered, biggest, press, ready, rect};
use support::{has_key, info, settle, step, wait};

/// Reduce Motion is one global switch: the test that turns it on runs alone.
static MOTION: RwLock<()> = RwLock::new(());

/// The pointer off the sidebar, which would hold a row in sight.
fn away(rt: &mut Runtime<State>) {
    rt.pointer_move(700.0, 400.0);
    rt.frame(0.0);
}

fn lists(s: &State, id: &str) -> bool {
    let v = s.view_state();
    v.sections.iter().any(|s| s.rows.iter().any(|r| r.id == id))
}

/// Opens row `id`'s menu and picks `item`.
fn pick(rt: &mut Runtime<State>, id: &str, item: &str) {
    let r = rect(rt, id);
    let (x, y) = (r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    settle(rt);
    rt.click(item);
    rt.frame(0.0);
    away(rt);
}

/// A section with one conversation left, the menu item that removes it, and what follows.
struct Case {
    section: &'static str,
    row: &'static str,
    item: &'static str,
    next: &'static str,
}

const CLOSED_DM: Case = Case {
    section: "LDEMOSTAR",
    row: "DDEMO1",
    item: "row-menu-close",
    next: "section-header-LDEMOPROJ",
};

const LEFT_CHANNEL: Case = Case {
    section: "LNWLSTAR",
    row: "CNWLREL",
    item: "row-menu-leave",
    next: "section-header-LNWLCHAN",
};

impl Case {
    fn header(&self) -> String {
        format!("section-header-{}", self.section)
    }

    /// The demo with `row` the only one of its section.
    fn ready(&self) -> Runtime<State> {
        let mut rt = if self.row == "CNWLREL" {
            let state = State::demo(None, false, chrono_tz::Tz::UTC, None);
            support::launch(state, true)
        } else {
            ready()
        };
        if self.row == "CNWLREL" {
            wait(&mut rt, "sections", |s| s.view_state().sections_editable);
            rt.click("workspace-tile-TDEMO2");
            rt.frame(0.0);
            wait(&mut rt, "the other workspace", |s| lists(s, self.row));
        } else {
            pick(&mut rt, "CDEMOFIRE", "row-menu-leave");
            answered(&mut rt, "left", |s| !lists(s, "CDEMOFIRE"));
            settle(&mut rt);
            pick(&mut rt, "CDEMOGEN", "row-menu-star");
            answered(&mut rt, "unstarred", |s| {
                let sections = &s.view_state().sections;
                let star = sections.iter().find(|s| s.id == "LDEMOSTAR");
                star.is_some_and(|s| s.rows.len() == 1)
            });
        }
        settle(&mut rt);
        rt
    }

    fn remove(&self, rt: &mut Runtime<State>) {
        pick(rt, self.row, self.item);
        answered(rt, "removed", |s| !lists(s, self.row));
    }
}

/// The top of `key` in each of `n` frames.
fn tops(rt: &mut Runtime<State>, key: &str, n: usize) -> Vec<f32> {
    (0..n)
        .map(|_| {
            step(rt, FRAME);
            rect(rt, key)[1]
        })
        .collect()
}

#[test]
fn a_section_folds_away_with_its_last_conversation() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    for case in [CLOSED_DM, LEFT_CHANNEL] {
        let mut rt = case.ready();
        let from = rect(&rt, case.next)[1];
        case.remove(&mut rt);
        let at = rect(&rt, case.next)[1];
        assert!((at - from).abs() < 0.5, "{}: a jump {from} {at}", case.row);

        let mut f = tops(&mut rt, case.next, 2);
        // Still drawn, and out of reach.
        for key in [case.row.to_string(), case.header()] {
            let e = info(&rt, &key);
            assert!(e.is_some_and(|e| e.inert), "{key} drawn, out of reach");
        }
        let r = info(&rt, case.row).unwrap().rect;
        rt.secondary_down(r[0] + 40.0, r[1] + 4.0);
        rt.secondary_up(r[0] + 40.0, r[1] + 4.0);
        rt.frame(0.0);
        assert!(!has_key(&rt, case.item), "it takes no input");

        f.extend(tops(&mut rt, case.next, 30));
        let end = f[f.len() - 1];
        // The header with its gap and the row.
        assert!(from - end > 50.0, "{}: {from} {f:?}", case.row);
        assert!(
            biggest(from, &f) < (from - end) * 0.6,
            "{}: a jump: {from} {f:?}",
            case.row
        );
        settle(&mut rt);
        assert!(!has_key(&rt, case.row) && !has_key(&rt, &case.header()));
        assert!(
            (rect(&rt, case.next)[1] - end).abs() < 0.5,
            "a jump at the end"
        );
    }
}

#[test]
fn a_section_that_comes_back_turns_round_and_one_that_appears_folds_in() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let case = CLOSED_DM;
    let mut rt = case.ready();
    // The DM is where Cmd+[ goes.
    for id in [case.row, "CDEMOENG"] {
        press(&mut rt, id);
        away(&mut rt);
        answered(&mut rt, id, |s| {
            s.view_state().selected.as_deref() == Some(id)
        });
        settle(&mut rt);
    }
    let whole = rect(&rt, case.next)[1];
    case.remove(&mut rt);
    let out = tops(&mut rt, case.next, 5);
    let mid = out[4];
    assert!(
        mid < whole - 1.0 && mid > whole - 50.0,
        "halfway: {whole} {out:?}"
    );
    support::press(&mut rt, Key::Command('['), Mods::CMD);
    answered(&mut rt, "back", |s| lists(s, case.row));
    let f = tops(&mut rt, case.next, 40);
    assert!((f[39] - whole).abs() < 0.5, "{whole} {f:?}");
    assert!(
        biggest(mid, &f) < (whole - mid) * 0.6,
        "a jump: {mid} {f:?}"
    );

    // A view without the section, then the next one with it again.
    settle(&mut rt);
    let section = case.section;
    rt.state
        .edit_view(|v| v.sections.retain(|s| s.id != section));
    rt.invalidate();
    settle(&mut rt);
    let gone = rect(&rt, case.next)[1];
    rt.update(|s, tx| {
        tx.instant();
        s.wake_refresh(tx, false)
    });
    rt.frame(0.0);
    let at = rect(&rt, case.next)[1];
    assert!((at - gone).abs() < 0.5, "a jump {gone} {at}");
    let f = tops(&mut rt, case.next, 30);
    assert!((f[29] - whole).abs() < 0.5, "{whole} {f:?}");
    assert!(
        biggest(gone, &f) < (whole - gone) * 0.6,
        "a jump: {gone} {f:?}"
    );
}

#[test]
fn a_section_leaves_at_once_with_reduce_motion() {
    let _motion = MOTION.write().unwrap_or_else(PoisonError::into_inner);
    let case = CLOSED_DM;
    let mut rt = case.ready();
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    case.remove(&mut rt);
    assert!(!has_key(&rt, &case.header()));
    let at = rect(&rt, case.next)[1];
    let f = tops(&mut rt, case.next, 20);
    assert!(f.iter().all(|y| (y - at).abs() < 0.5), "{at} {f:?}");
    rt.set_system_reduced_motion(false);
}
