//! Collapsing and expanding a sidebar section or an Unreads group eases: what follows glides
//! while the rows open or close beneath the header. No row is drawn over another, the header
//! stays, a second click turns back from where it is, and Reduce Motion folds at once.

mod support;
use rune::{Env, Runtime, Tx};
use rusty_slack::ui::{self, State};
use slack_core::{ChannelKind, MediaKey, SectionKind};
use std::sync::{PoisonError, RwLock};
use std::time::{Duration, Instant};
use support::folds::{
    FRAME, HEADER, HIDDEN, NEXT, PROJECTS, biggest, click, click_section, in_a11y, ready, rect,
};
use support::{focused_key, has_key, info, settle, step, wait};

/// Reduce Motion is one global switch: the test that turns it on runs alone.
static MOTION: RwLock<()> = RwLock::new(());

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

#[test]
fn a_shut_section_has_no_rows_once_it_closed_and_opening_still_eases() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    let open = rect(&rt, NEXT)[1];
    assert!(has_key(&rt, HIDDEN) && in_a11y(&rt, HIDDEN));
    click(&mut rt);
    settle(&mut rt);
    assert!(!has_key(&rt, HIDDEN), "no element");
    assert!(!in_a11y(&rt, HIDDEN), "nothing for a screen reader");
    assert!(has_key(&rt, "CDEMOENG") && in_a11y(&rt, "CDEMOENG"));
    let shut = rect(&rt, NEXT)[1];
    click(&mut rt);
    let f = frames(&mut rt, 30);
    assert!((f[29] - open).abs() < 0.5, "opens again: {f:?}");
    assert!(biggest(shut, &f) < (open - shut) * 0.5, "it eases: {f:?}");
}

/// Collapsed before it was ever drawn, as at launch: nothing is built, no picture asked for.
#[test]
fn a_section_that_starts_shut_builds_no_rows_and_requests_no_images() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    rt.state.edit_view(|v| {
        let sec = v.sections.iter_mut();
        let sec = sec
            .into_iter()
            .find(|s| s.kind == SectionKind::DirectMessages);
        let sec = sec.unwrap();
        let im = sec.rows.iter().find(|r| r.kind == ChannelKind::Im).unwrap();
        let mut row = im.clone();
        (row.unread, row.mentions) = (false, 0);
        sec.collapsed = true;
        sec.rows.clear();
        for i in 0..50 {
            row.id = format!("DSHUT{i}");
            row.avatar = Some(MediaKey(format!("demo:shut-{i}")));
            row.collapsed_hidden = true;
            sec.rows.push(row.clone());
        }
    });
    rt.invalidate();
    settle(&mut rt);
    assert!(!has_key(&rt, "DSHUT0") && !in_a11y(&rt, "DSHUT0"));
    let requests = rt.state.media_requests();
    let asked = requests.iter();
    assert_eq!(asked.filter(|k| k.0.contains("shut-")).count(), 0);
}

#[test]
fn switching_workspace_folds_nothing() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    // Both on Slack's own sections, whose ids are the same in every workspace.
    for (team, shut) in [("TDEMO", false), ("TDEMO2", true)] {
        state.edit_view_in(team, |v| {
            let sec = v.sections.iter_mut();
            let sec = sec.into_iter().find(|s| s.kind == SectionKind::Channels);
            let sec = sec.unwrap();
            sec.id = "channels".into();
            sec.collapsed = shut;
            for r in &mut sec.rows {
                r.collapsed_hidden = shut && !r.unread && r.mentions == 0;
            }
        });
    }
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 900.0), env);
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    settle(&mut rt);
    let places = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("section-")))
            .filter(|e| !e.exiting)
            .map(|e| (e.key.unwrap(), e.rect))
            .collect::<Vec<_>>()
    };
    let mut before = places(&rt);
    for team in ["TDEMO2", "TDEMO", "TDEMO2"] {
        rt.click(&format!("workspace-tile-{team}"));
        rt.frame(0.0);
        step(&mut rt, FRAME);
        let first = places(&rt);
        settle(&mut rt);
        assert_eq!(first, places(&rt), "{team} lands whole");
        assert_ne!(first, before, "{team} shows");
        before = first;
    }
}

/// A switch in the middle of a close: both workspaces land whole, and so does the way back.
#[test]
fn a_workspace_switch_in_the_middle_of_a_close_lands_whole() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), env);
    rt.frame(0.0);
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    let open = rect(&rt, NEXT)[1];
    click(&mut rt);
    for _ in 0..4 {
        step(&mut rt, FRAME);
    }
    assert!(has_key(&rt, HIDDEN), "still closing");
    rt.click("workspace-tile-TDEMO2");
    rt.frame(0.0);
    settle(&mut rt);
    rt.click("workspace-tile-TDEMO");
    rt.frame(0.0);
    step(&mut rt, FRAME);
    let shut = rect(&rt, NEXT)[1];
    assert!(!has_key(&rt, HIDDEN) && open - shut > 20.0);
    settle(&mut rt);
    assert!((rect(&rt, NEXT)[1] - shut).abs() < 0.5);
}

/// The window closes mid-fold: Rune discards the callbacks, and the fold is over.
#[test]
fn a_discarded_frame_ends_the_fold() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    click(&mut rt);
    step(&mut rt, FRAME);
    assert!(has_key(&rt, HIDDEN), "still closing");
    rt.with_scoped_driver(|core, app| core.cancel_after_presented(app));
    rt.frame(FRAME);
    assert!(!has_key(&rt, HIDDEN), "its rows stay in the tree");
}
