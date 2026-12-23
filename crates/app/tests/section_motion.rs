//! Collapsing and expanding a sidebar section or an Unreads group eases: what follows glides
//! while the rows open or close beneath the header. No row is drawn over another, the header
//! stays, a second click turns back from where it is, and Reduce Motion folds at once.

mod support;
use rune::{Env, Runtime, Tx};
use rusty_slack::ui::{self, State};
use slack_core::ViewStatus;
use std::sync::{PoisonError, RwLock};
use std::time::{Duration, Instant};
use support::{demo_runtime_keys, focused_key, info, settle, step, wait};

const PROJECTS: &str = "LDEMOPROJ";
const HEADER: &str = "section-header-LDEMOPROJ";
/// The section after Projects.
const NEXT: &str = "section-header-LDEMOCHAN";
const FRAME: f64 = 1.0 / 60.0;
/// Reduce Motion is one global switch: the test that turns it on runs alone.
static MOTION: RwLock<()> = RwLock::new(());

fn rect(rt: &Runtime<State>, k: &str) -> [f32; 4] {
    info(rt, k).unwrap_or_else(|| panic!("{k} not shown")).rect
}

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt
}

/// Presses `key` and lets core answer in a wake-up commit, as in the app: no time passes.
fn press(rt: &mut Runtime<State>, key: &str) {
    let r = rect(rt, key);
    let (x, y) = (r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(0.0);
}

fn collapsed(rt: &Runtime<State>, id: &str) -> bool {
    let v = rt.state.view_state();
    v.sections.iter().any(|s| s.id == id && s.collapsed)
}

fn click(rt: &mut Runtime<State>) {
    click_section(rt, PROJECTS);
}

fn click_section(rt: &mut Runtime<State>, id: &str) {
    let was = collapsed(rt, id);
    press(rt, &format!("section-header-{id}"));
    let deadline = Instant::now() + Duration::from_secs(20);
    while collapsed(rt, id) == was {
        assert!(Instant::now() < deadline, "core never answered");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx: &mut Tx| {
            // As in the app, where a commit no input caused lands unless it asks to animate.
            tx.instant();
            s.wake_refresh(tx, false)
        });
        // A frame per wake-up: one that lands must not land the next one's animation.
        rt.frame(0.0);
    }
    rt.frame(0.0);
}

/// What of each Projects row shows: [top, bottom], cut by the fold around it. In drawing order,
/// between its header and the next one.
fn shown(rt: &Runtime<State>) -> Vec<(String, f32, f32)> {
    let v = rt.state.view_state();
    let sec = v.sections.iter().find(|s| s.id == PROJECTS).unwrap();
    let open = v.selected.as_deref();
    // A fold is named after the first row of its run.
    let (mut first, mut keys) = (None, vec![(HEADER.to_string(), None)]);
    for r in &sec.rows {
        if slack_core::hidden_when_collapsed(r, open) {
            first.get_or_insert_with(|| format!("fold-{PROJECTS}-{}", r.id));
        } else {
            first = None;
        }
        keys.push((r.id.clone(), first.clone()));
    }
    keys.push((NEXT.to_string(), None));
    keys.into_iter()
        .filter_map(|(k, fold)| {
            let r = info(rt, &k)?.rect;
            let cut = fold.map_or(r[1] + r[3], |f| {
                let f = rect(rt, &f);
                (r[1] + r[3]).min(f[1] + f[3])
            });
            (cut - r[1] > 0.5).then_some((k, r[1], cut))
        })
        .collect()
}

fn assert_apart(rows: &[(String, f32, f32)]) {
    for w in rows.windows(2) {
        assert!(w[1].1 >= w[0].2 - 0.5, "{w:?} overlap in {rows:?}");
    }
}

/// `n` frames of the next header's top, checking no row overlaps another and the header stays.
fn frames(rt: &mut Runtime<State>, n: usize) -> Vec<f32> {
    let head = rect(rt, HEADER)[1];
    (0..n)
        .map(|_| {
            step(rt, FRAME);
            assert_apart(&shown(rt));
            assert!((rect(rt, HEADER)[1] - head).abs() < 0.5, "the header stays");
            rect(rt, NEXT)[1]
        })
        .collect()
}

/// The biggest move between two frames, the start included.
fn biggest(start: f32, f: &[f32]) -> f32 {
    let mut last = start;
    f.iter().fold(0.0, |m, &y| {
        let d = (y - last).abs();
        last = y;
        m.max(d)
    })
}

#[test]
fn folding_takes_medium_and_the_kept_rows_never_leave() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    let open = rect(&rt, NEXT)[1];
    let kept = ["CDEMOENG", "CDEMORND"];
    click(&mut rt);
    assert!(
        (rect(&rt, NEXT)[1] - open).abs() < 0.5,
        "starts where it was"
    );
    for i in 0..6 {
        step(&mut rt, FRAME);
        if i == 2 {
            let closing = shown(&rt).iter().any(|r| r.0 == "CDEMODSN");
            assert!(closing, "a row closes, it does not vanish");
        }
        for k in kept {
            assert!(
                shown(&rt).iter().any(|r| r.0 == k && r.2 - r.1 > 27.0),
                "{k}"
            );
        }
    }
    let mid = rect(&rt, NEXT)[1];
    step(&mut rt, 0.2);
    let shut = rect(&rt, NEXT)[1];
    assert!(shut < mid && mid < open, "{open} {mid} {shut}");
    step(&mut rt, 0.1);
    assert!((rect(&rt, NEXT)[1] - shut).abs() < 0.5, "done after 250 ms");
}

#[test]
fn folding_and_turning_back_never_overlaps_or_jumps() {
    let _motion = MOTION.write().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    let open = rect(&rt, NEXT)[1];
    click(&mut rt);
    let half = frames(&mut rt, 4);
    let at = *half.last().unwrap();
    click(&mut rt);
    let back = frames(&mut rt, 30);
    assert!((back[29] - open).abs() < 0.5, "opens again: {back:?}");
    click(&mut rt);
    let shut = frames(&mut rt, 30);
    let by = open - shut[29];
    assert!(by > 20.0, "it folds: {shut:?}");
    for (start, f) in [(open, &half), (at, &back), (open, &shut)] {
        assert!(biggest(start, f) < by * 0.5, "a jump: {start} {f:?}");
    }

    // Then with Reduce Motion.
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    let from = rect(&rt, NEXT)[1];
    click(&mut rt);
    let first = rect(&rt, NEXT)[1];
    assert!((first - from).abs() > 20.0, "it opens at once");
    settle(&mut rt);
    assert!((rect(&rt, NEXT)[1] - first).abs() < 0.5);
}

#[test]
fn a_row_that_turns_unread_in_a_collapsed_section_lands_at_once() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    click(&mut rt);
    settle(&mut rt);
    // As a wake-up from core: a commit no input caused.
    rt.update(|s, tx: &mut Tx| {
        tx.instant();
        s.edit_view(|v| {
            let sec = v.sections.iter_mut().find(|s| s.id == PROJECTS).unwrap();
            let row = sec.rows.iter_mut().find(|r| r.id == "CDEMODSN").unwrap();
            row.unread = true;
            row.collapsed_hidden = false;
        })
    });
    step(&mut rt, FRAME);
    let first = rect(&rt, NEXT)[1];
    assert!(
        shown(&rt)
            .iter()
            .any(|r| r.0 == "CDEMODSN" && r.2 - r.1 > 27.0)
    );
    settle(&mut rt);
    assert!((rect(&rt, NEXT)[1] - first).abs() < 0.5);
}

/// The same for a group of the Unreads view, by its header.
#[test]
fn folding_an_unreads_group_eases_what_follows_beneath_its_header() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    rt.click("top-unreads");
    wait(&mut rt, "the unreads", |s| {
        let v = s.view_state().view.as_ref();
        v.is_some_and(|d| {
            let g = d.unreads();
            g.len() > 1 && g.iter().all(|g| g.state == ViewStatus::Ready)
        })
    });
    settle(&mut rt);
    let v = rt.state.view_state().view.clone().unwrap();
    let ids: Vec<&str> = v.unreads().iter().map(|g| g.channel.as_str()).collect();
    let head = format!("unread-header-{}", ids[0]);
    let body = format!("unread-body-{}", ids[0]);
    let next = format!("unread-header-{}", ids[1]);
    let (at, open) = (rect(&rt, &head)[1], rect(&rt, &next)[1]);
    // Left of the name: the caret. The click folds at once, core has no part in it.
    for (turns_back, frames) in [(false, 5), (true, 30), (false, 30)] {
        let start = rect(&rt, &next)[1];
        press(&mut rt, &head);
        let mut ys = Vec::new();
        for _ in 0..frames {
            step(&mut rt, FRAME);
            let (f, n) = (rect(&rt, &body), rect(&rt, &next));
            assert!(n[1] >= f[1] + f[3] - 0.5, "drawn over: {f:?} {n:?}");
            assert!((rect(&rt, &head)[1] - at).abs() < 0.5, "the header stays");
            ys.push(n[1]);
        }
        let end = ys[ys.len() - 1];
        assert!(biggest(start, &ys) < (open - at) * 0.35, "a jump: {ys:?}");
        if turns_back {
            assert!((end - open).abs() < 0.5, "opens again: {ys:?}");
        } else {
            assert!(end < start - 20.0, "it folds: {ys:?}");
        }
    }
}

/// Scrolled to the top, the middle and the end of a short window: the list never jumps, also at
/// the end, where folding shrinks it below the scroll position.
#[test]
fn folding_in_a_scrolled_sidebar_never_jumps() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    const LIST: &str = "sidebar-rows";
    const AFTER: &str = "section-header-LDEMODMS";
    for part in [0.0, 0.5, 1.0] {
        let env = Env::new(true, 1.0);
        let mut rt = Runtime::new(support::demo_state(), ui::view, (1200.0, 500.0), env);
        rt.frame(0.0);
        wait(&mut rt, "sections", |s| s.view_state().sections_editable);
        let max = rt.scroll_max_f64(LIST).unwrap().1;
        assert!(max > 60.0, "the list scrolls: {max}");
        rt.update(|_, tx| tx.scroll_to_instant(LIST, 0.0, (max * part) as f32));
        rt.settle_all();
        settle(&mut rt);
        for turn in ["folds", "opens"] {
            let start = [rect(&rt, "CDEMOENG")[1], rect(&rt, AFTER)[1]];
            click_section(&mut rt, "LDEMOCHAN");
            let f: Vec<[f32; 2]> = (0..30)
                .map(|_| {
                    step(&mut rt, FRAME);
                    [rect(&rt, "CDEMOENG")[1], rect(&rt, AFTER)[1]]
                })
                .collect();
            for i in 0..2 {
                let ys: Vec<f32> = f.iter().map(|y| y[i]).collect();
                assert!(biggest(start[i], &ys) < 45.0, "{turn} at {part}: {ys:?}");
            }
            settle(&mut rt);
        }
    }
}

/// A row that starts folding is a new element to Rune: keyboard focus stays on it. Engineering
/// is unread; marking it read from its menu moves it into a fold while it holds the focus.
#[test]
fn a_focused_row_keeps_the_focus_when_it_is_read() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    rt.update(|_, tx| tx.focus("CDEMOENG", true));
    step(&mut rt, FRAME);
    let r = rect(&rt, "CDEMOENG");
    rt.pointer_move(r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.secondary_down(r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.secondary_up(r[0] + 40.0, r[1] + r[3] / 2.0);
    settle(&mut rt);
    rt.click("row-menu-read");
    settle(&mut rt);
    let unread = |rt: &Runtime<State>| {
        let v = rt.state.view_state();
        let mut rows = v.sections.iter().flat_map(|s| &s.rows);
        rows.any(|r| r.id == "CDEMOENG" && r.unread)
    };
    let before = focused_key(&rt);
    let deadline = Instant::now() + Duration::from_secs(20);
    while unread(&rt) {
        assert!(Instant::now() < deadline, "core never answered");
        std::thread::sleep(Duration::from_millis(10));
        rt.update(|s, tx: &mut Tx| {
            tx.instant();
            s.wake_refresh(tx, false)
        });
        rt.frame(0.0);
    }
    step(&mut rt, FRAME);
    assert_eq!(before.as_deref(), Some("CDEMOENG"));
    assert_eq!(focused_key(&rt).as_deref(), Some("CDEMOENG"));
}
