//! A row a collapsed section keeps (open or unread) eases out when it stops being kept, and in
//! when it starts.

mod support;
use rune::{Env, Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use slack_core::Status;
use std::sync::{PoisonError, RwLock};
use support::folds::{
    FRAME, HIDDEN, NEXT, answered, answered_with, biggest, click, click_section, in_a11y, press,
    ready, rect,
};
use support::{has_key, info, settle, step, wait};

/// Reduce Motion is one global switch: the test that turns it on runs alone.
static MOTION: RwLock<()> = RwLock::new(());

fn opened(rt: &mut Runtime<State>, id: &str) {
    answered(rt, id, |s| s.view_state().selected.as_deref() == Some(id));
}

fn select(rt: &mut Runtime<State>, id: &str) {
    press(rt, id);
    opened(rt, id);
}

/// Cmd+[: the conversation before, also one a shut section no longer shows.
fn back(rt: &mut Runtime<State>, id: &str) {
    support::press(rt, Key::Command('['), Mods::CMD);
    opened(rt, id);
}

/// The top of the header after Projects in each of `n` frames.
fn follows(rt: &mut Runtime<State>, n: usize) -> Vec<f32> {
    (0..n)
        .map(|_| {
            step(rt, FRAME);
            rect(rt, NEXT)[1]
        })
        .collect()
}

/// A row's worth of movement from `from` to `to` in more than one step, done in 250 ms.
fn assert_eases(from: f32, to: f32, f: &[f32]) {
    assert!((from - to).abs() > 20.0, "nothing moved: {from} {to} {f:?}");
    assert!((f[f.len() - 1] - to).abs() < 0.5, "{from} {to} {f:?}");
    assert!(biggest(from, f) < (from - to).abs() * 0.6, "a jump: {f:?}");
    assert!((f[17] - to).abs() < 1.0, "longer than MEDIUM: {f:?}");
}

/// Projects collapsed around the open conversation and the unread one; `other` is elsewhere.
fn collapsed_around_the_open_row() -> (Runtime<State>, String, f32, f32) {
    let mut rt = ready();
    let open = rect(&rt, NEXT)[1];
    let v = rt.state.view_state();
    let other = v.sections.iter().find(|s| s.id == "LDEMOCHAN").unwrap();
    let other = other
        .rows
        .iter()
        .find(|r| Some(&r.id) != v.selected.as_ref());
    let other = other.unwrap().id.clone();
    select(&mut rt, HIDDEN);
    click(&mut rt);
    settle(&mut rt);
    assert!(has_key(&rt, HIDDEN), "kept while open");
    let kept = rect(&rt, NEXT)[1];
    (rt, other, kept, open)
}

#[test]
fn a_kept_row_eases_out_when_another_conversation_opens_and_back_in() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let (mut rt, other, kept, open) = collapsed_around_the_open_row();
    select(&mut rt, &other);
    assert!(
        (rect(&rt, NEXT)[1] - kept).abs() < 0.5,
        "starts where it was"
    );
    let out = follows(&mut rt, 30);
    let gone = out[29];
    assert_eases(kept, gone, &out);
    assert!(!has_key(&rt, HIDDEN) && !in_a11y(&rt, HIDDEN));
    // It starts being kept while the section stays shut.
    back(&mut rt, HIDDEN);
    let f = follows(&mut rt, 30);
    assert_eases(gone, kept, &f);
    assert!(has_key(&rt, HIDDEN));

    // Reselected halfway: from the height it has.
    select(&mut rt, &other);
    let out = follows(&mut rt, 4);
    let mid = out[3];
    assert!(mid > gone + 1.0 && mid < kept - 1.0, "{out:?}");
    back(&mut rt, HIDDEN);
    let f = follows(&mut rt, 30);
    assert!((f[29] - kept).abs() < 0.5, "{f:?}");
    assert!(
        biggest(mid, &f) < (kept - gone) * 0.6,
        "a jump: {mid} {f:?}"
    );

    // Expanded halfway: the same.
    select(&mut rt, &other);
    let mid = follows(&mut rt, 4)[3];
    click(&mut rt);
    assert!((rect(&rt, NEXT)[1] - mid).abs() < 0.5, "a jump at {mid}");
    let f = follows(&mut rt, 30);
    assert!((f[29] - open).abs() < 0.5, "it opens: {open} {f:?}");
    assert!(
        biggest(mid, &f) < (f[29] - mid) * 0.35,
        "a jump: {mid} {f:?}"
    );
    assert!(has_key(&rt, HIDDEN));
}

#[test]
fn an_unread_that_is_read_eases_out_of_a_shut_section() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    click(&mut rt);
    settle(&mut rt);
    let kept = rect(&rt, NEXT)[1];
    let r = rect(&rt, "CDEMOENG");
    rt.pointer_move(r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.secondary_down(r[0] + 40.0, r[1] + r[3] / 2.0);
    rt.secondary_up(r[0] + 40.0, r[1] + r[3] / 2.0);
    settle(&mut rt);
    rt.click("row-menu-read");
    answered(&mut rt, "read", |s| {
        let mut rows = s.view_state().sections.iter().flat_map(|s| &s.rows);
        rows.any(|r| r.id == "CDEMOENG" && !r.unread)
    });
    let f = follows(&mut rt, 30);
    assert_eases(kept, f[29], &f);
    assert!(!has_key(&rt, "CDEMOENG"));
}

/// What the cache showed changes when the first sync lands: no easing.
#[test]
fn a_row_that_stops_being_kept_while_loading_or_with_reduce_motion_leaves_at_once() {
    let _motion = MOTION.write().unwrap_or_else(PoisonError::into_inner);
    for reduced in [false, true] {
        let (mut rt, other, kept, _) = collapsed_around_the_open_row();
        if reduced {
            rt.set_system_reduced_motion(true);
            rt.frame(FRAME);
        }
        let loading = |s: &mut State| {
            if !reduced {
                s.edit_view(|v| v.status = Status::Loading);
            }
        };
        loading(&mut rt.state);
        press(&mut rt, &other);
        let landed = |s: &State| s.view_state().selected.as_deref() == Some(&*other);
        answered_with(&mut rt, &other, loading, landed);
        // No fold holds it. Under Loading what follows still moves as the status swap does.
        assert!(!has_key(&rt, HIDDEN), "reduced {reduced}");
        if reduced {
            let gone = rect(&rt, NEXT)[1];
            assert!(kept - gone > 20.0, "{kept} {gone}");
            let f = follows(&mut rt, 20);
            assert!(f.iter().all(|y| (y - gone).abs() < 0.5), "{f:?}");
        }
        rt.set_system_reduced_motion(false);
        rt.frame(FRAME);
    }
}

#[test]
fn a_workspace_switch_eases_no_kept_row() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut state = State::demo(None, false, chrono_tz::Tz::UTC, None);
    state.record_commands();
    let env = Env::new(true, 1.0);
    let mut rt = Runtime::new(state, ui::view, (1200.0, 800.0), env);
    rt.on_key = Some(ui::on_key);
    rt.frame(0.0);
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    select(&mut rt, HIDDEN);
    click(&mut rt);
    settle(&mut rt);
    let kept = rect(&rt, NEXT)[1];
    rt.click("workspace-tile-TDEMO2");
    rt.frame(0.0);
    settle(&mut rt);
    rt.click("workspace-tile-TDEMO");
    rt.frame(0.0);
    let f = follows(&mut rt, 10);
    assert!(f.iter().all(|y| (y - kept).abs() < 0.5), "{kept} {f:?}");
    assert!(has_key(&rt, HIDDEN));
}

const CHANNELS: &str = "LDEMOCHAN";
const AFTER_CHANNELS: &str = "section-header-LDEMODMS";

/// The rows of Channels a shut section hides.
fn hidden_channels(rt: &Runtime<State>) -> Vec<String> {
    let v = rt.state.view_state();
    let sec = v.sections.iter().find(|s| s.id == CHANNELS).unwrap();
    let rows = sec.rows.iter().filter(|r| !r.unread && r.mentions == 0);
    rows.map(|r| r.id.clone()).collect()
}

/// How much of row `id`'s own fold shows.
fn row_height(rt: &Runtime<State>, id: &str) -> f32 {
    info(rt, &format!("fold-row-{CHANNELS}-{id}")).map_or(0.0, |e| e.rect[3])
}

#[test]
fn a_kept_row_that_stops_being_kept_while_easing_in_turns_back() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    let h = hidden_channels(&rt);
    let (first, second) = (h[0].clone(), h[1].clone());
    select(&mut rt, HIDDEN);
    for id in [&first, &second] {
        select(&mut rt, id);
        settle(&mut rt);
    }
    select(&mut rt, HIDDEN);
    click_section(&mut rt, CHANNELS);
    settle(&mut rt);
    let shut = rect(&rt, AFTER_CHANNELS)[1];
    back(&mut rt, &second);
    follows(&mut rt, 4);
    let mid = row_height(&rt, &second);
    assert!(mid > 1.0 && mid < 27.0, "halfway in: {mid}");
    back(&mut rt, &first);
    let f: Vec<f32> = (0..30)
        .map(|_| {
            step(&mut rt, FRAME);
            row_height(&rt, &second)
        })
        .collect();
    assert!(f[29] < 0.5, "it leaves: {f:?}");
    assert!(biggest(mid, &f) < 28.0 * 0.6, "a jump: {mid} {f:?}");
    // One frame may still open while the turn waits for a commit of its own.
    assert!(f[1..].windows(2).all(|w| w[1] <= w[0] + 0.5), "{mid} {f:?}");
    // The first one took its place.
    let end = rect(&rt, AFTER_CHANNELS)[1];
    assert!((end - shut - 28.0).abs() < 1.0, "{shut} {end}");
}

#[test]
fn expanding_while_a_kept_row_leaves_opens_without_a_jump() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    for (row, wait) in [(0, 4), (0, 11), (0, 13), (2, 4), (2, 8), (2, 11), (2, 13)] {
        let mut rt = ready();
        let id = hidden_channels(&rt)[row].clone();
        let open = rect(&rt, AFTER_CHANNELS)[1];
        select(&mut rt, HIDDEN);
        settle(&mut rt);
        select(&mut rt, &id);
        click_section(&mut rt, CHANNELS);
        settle(&mut rt);
        select(&mut rt, HIDDEN);
        let next = |rt: &mut Runtime<State>| {
            step(rt, FRAME);
            rect(rt, AFTER_CHANNELS)[1]
        };
        let mut from = rect(&rt, AFTER_CHANNELS)[1];
        for _ in 0..wait {
            from = next(&mut rt);
        }
        click_section(&mut rt, CHANNELS);
        let at = rect(&rt, AFTER_CHANNELS)[1];
        assert!(
            (at - from).abs() < 0.5,
            "row {row} wait {wait}: {from} {at}"
        );
        let f: Vec<f32> = (0..30).map(|_| next(&mut rt)).collect();
        assert!(
            (f[29] - open).abs() < 0.5,
            "row {row} wait {wait}: {open} {f:?}"
        );
        assert!(
            biggest(from, &f) < (open - from) * 0.35,
            "row {row} wait {wait}: a jump: {from} {f:?}"
        );
        assert!(
            f.windows(2).all(|w| w[1] >= w[0] - 0.5),
            "row {row} wait {wait}: back: {from} {f:?}"
        );
    }
}

/// A hidden row that starts being kept while its section is still folding (#122): its run does
/// not split until the section is at rest, so what follows never jumps.
#[test]
fn a_row_kept_while_its_section_folds_jumps_nothing() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    for opening in [true, false] {
        let mut rt = ready();
        let id = hidden_channels(&rt)[1].clone();
        let open = rect(&rt, AFTER_CHANNELS)[1];
        // `id` is where Cmd+[ goes.
        select(&mut rt, &id);
        select(&mut rt, HIDDEN);
        if opening {
            click_section(&mut rt, CHANNELS);
            settle(&mut rt);
        }
        let start = rect(&rt, AFTER_CHANNELS)[1];
        click_section(&mut rt, CHANNELS);
        let next = |rt: &mut Runtime<State>| {
            step(rt, FRAME);
            rect(rt, AFTER_CHANNELS)[1]
        };
        let mut f: Vec<f32> = (0..5).map(|_| next(&mut rt)).collect();
        let mid = f[4];
        assert!((mid - start).abs() > 1.0, "not moving yet: {start} {f:?}");
        assert!(mid > start || !opening, "{f:?}");
        back(&mut rt, &id);
        f.push(rect(&rt, AFTER_CHANNELS)[1]);
        f.extend((0..60).map(|_| next(&mut rt)));
        let end = f[f.len() - 1];
        assert!(info(&rt, &id).is_some(), "opening {opening}: kept");
        if opening {
            assert!((end - open).abs() < 0.5, "{open} {f:?}");
            assert!(f.windows(2).all(|w| w[1] >= w[0] - 0.5), "back: {f:?}");
        } else {
            // It shuts around the row, which then eases in.
            assert!(row_height(&rt, &id) > 27.0, "{f:?}");
        }
        let travel = (open - end).abs().max((end - start).abs());
        assert!(
            biggest(start, &f) < travel * 0.35,
            "opening {opening}: a jump of {}: {start} {f:?}",
            biggest(start, &f)
        );
    }
}

/// Data that is only loading lands at once, also when the row waited for its section to rest.
#[test]
fn a_row_kept_meanwhile_lands_at_once_while_loading() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = ready();
    let id = hidden_channels(&rt)[1].clone();
    select(&mut rt, &id);
    select(&mut rt, HIDDEN);
    click_section(&mut rt, CHANNELS);
    for _ in 0..5 {
        step(&mut rt, FRAME);
    }
    back(&mut rt, &id);
    rt.state.edit_view(|v| v.status = Status::Loading);
    let f: Vec<f32> = (0..60)
        .map(|_| {
            step(&mut rt, FRAME);
            row_height(&rt, &id)
        })
        .collect();
    assert!(f[59] > 27.0, "kept: {f:?}");
    let eased = f.iter().any(|h| *h > 0.5 && *h < 27.0);
    assert!(!eased, "it eases in: {f:?}");
}
