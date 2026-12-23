//! Collapsing and expanding a sidebar section or an Unreads group eases: what follows glides
//! while the rows open or close beneath the header. No row is drawn over another, the header
//! stays, a second click turns back from where it is, and Reduce Motion folds at once.

mod support;
use rune::{Env, Key, Mods, Runtime, Tx};
use rusty_slack::ui::{self, State};
use slack_core::{ChannelKind, MediaKey, SectionKind, ViewBody, ViewStatus};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};
use support::{demo_runtime_keys, focused_key, has_key, info, settle, step, wait};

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
            let n = rect(&rt, &next);
            // The group is one block only while it moves.
            if let Some(f) = info(&rt, &body) {
                let f = f.rect;
                assert!(n[1] >= f[1] + f[3] - 0.5, "drawn over: {f:?} {n:?}");
            }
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

/// Projects rows that are not unread, mentioned or open: a shut section has none of them.
const HIDDEN: &str = "CDEMODSN";

fn in_a11y(rt: &Runtime<State>, k: &str) -> bool {
    rt.accessibility_json()
        .to_string()
        .contains(&format!("\"{k}\""))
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

/// At rest the Unreads list is its single rows, so its length is theirs, also after a group
/// folded and opened again.
#[test]
fn the_unreads_list_at_rest_is_the_sum_of_its_rows() {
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
    let rows = |rt: &Runtime<State>| {
        let of = |p: &str| {
            rt.elements()
                .into_iter()
                .filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with(p)) && !e.exiting)
                .collect::<Vec<_>>()
        };
        assert!(of("unread-body-").is_empty(), "no block at rest");
        let list = rect(rt, "unread-rows");
        let all: Vec<_> = ["unread-header-", "unread-row-"]
            .iter()
            .flat_map(|p| of(p))
            .collect();
        let sum: f32 = all.iter().map(|e| e.rect[3]).sum();
        let last = all.iter().fold(0.0f32, |m, e| m.max(e.rect[1] + e.rect[3]));
        // The list's own bottom padding is all that follows the last row.
        let pad = list[1] + list[3] - last;
        assert!((list[3] - sum - pad).abs() < 1.0, "{list:?} {sum} {pad}");
        (of("unread-row-").len(), list[3], pad)
    };
    let start = rows(&rt);
    let v = rt.state.view_state().view.clone().unwrap();
    let head = format!("unread-header-{}", v.unreads()[0].channel);
    press(&mut rt, &head);
    settle(&mut rt);
    let shut = rows(&rt);
    assert!(shut.0 < start.0 && shut.1 < start.1, "{start:?} {shut:?}");
    assert!((shut.2 - start.2).abs() < 0.5);
    press(&mut rt, &head);
    settle(&mut rt);
    let again = rows(&rt);
    assert_eq!(again.0, start.0);
    assert!((again.1 - start.1).abs() < 0.5, "{start:?} {again:?}");
}

/// The Unreads view with five groups of `n` rows each, in a 1200x800 window.
fn long_unreads(n: usize) -> Runtime<State> {
    let mut rt = ready();
    rt.click("top-unreads");
    wait(&mut rt, "the unreads", |s| {
        let v = s.view_state().view.as_ref();
        v.is_some_and(|d| {
            let g = d.unreads();
            !g.is_empty() && g.iter().all(|g| g.state == ViewStatus::Ready)
        })
    });
    rt.state.edit_view(|v| {
        let data = Arc::make_mut(v.view.as_mut().unwrap());
        let ViewBody::Unreads(groups) = &mut data.body else {
            panic!("not the unreads");
        };
        let base = groups[0].clone();
        *groups = (0..5)
            .map(|g| {
                let mut group = base.clone();
                group.channel = format!("CFOLD{g}");
                group.rows = (0..n)
                    .map(|r| {
                        let mut row = (*base.rows[0]).clone();
                        row.ts = format!("{}.{r:06}", 1_700_000_000 + g);
                        Arc::new(row)
                    })
                    .collect();
                group
            })
            .collect();
    });
    rt.invalidate();
    settle(&mut rt);
    rt
}

/// Scrolls so that the top of `key` is `above` px over the top of the Unreads list, and gives
/// that top.
fn scroll_past(rt: &mut Runtime<State>, key: &str, above: f32) -> f32 {
    // Not scrolled yet, the rows start at the viewport's top.
    let top = rect(rt, "unread-rows")[1];
    // Down a step at a time until it is drawn, then to its exact place.
    let by = |rt: &mut Runtime<State>, y: f32| {
        rt.update(|_, tx| tx.scroll_by_f64("unread-rows", None, Some(f64::from(y))));
        settle(rt);
    };
    for _ in 0..40 {
        if info(rt, key).is_some_and(|i| i.rect[1] < top + 600.0) {
            break;
        }
        by(rt, 300.0);
    }
    let d = rect(rt, key)[1] - top + above;
    by(rt, d);
    top
}

/// The top of `key` in each of 30 frames, `None` while it is not drawn.
fn tops(rt: &mut Runtime<State>, key: &str) -> Vec<Option<f32>> {
    (0..30)
        .map(|_| {
            step(rt, FRAME);
            info(rt, key).map(|i| i.rect[1])
        })
        .collect()
}

/// Left on a group whose header is scrolled off brings the folded header back into view.
#[test]
fn folding_by_key_brings_the_header_into_view() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let head = "unread-header-CFOLD2";
    for rows in [14, 30] {
        for above in [60.0, 200.0, 400.0, 700.0] {
            let mut rt = long_unreads(rows);
            for _ in 0..2 {
                support::press(&mut rt, Key::Down, Mods::NONE);
            }
            let top = scroll_past(&mut rt, head, above);
            support::press(&mut rt, Key::Left, Mods::NONE);
            let ys = tops(&mut rt, head);
            let end = ys[29];
            assert!(
                end.is_some_and(|y| y >= top - 0.5 && y < 780.0),
                "{rows} rows, {above} above: {ys:?}"
            );
            // The block gives way to nothing after 250 ms: the header holds still through it.
            for w in ys[14..].windows(2) {
                let d = (w[1].unwrap() - w[0].unwrap()).abs();
                assert!(d < 8.0, "{rows} rows, {above} above: a jump {ys:?}");
            }
        }
    }
}

/// A click in the middle and at the end of a scrolled list: the hand-over between single rows
/// and one block moves nothing by itself.
#[test]
fn folding_in_a_scrolled_unreads_list_never_jumps() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    for (group, above) in [(2, -100.0), (4, -300.0)] {
        // Eight rows: the last header still shows with the list at its end.
        let mut rt = long_unreads(8);
        let head = format!("unread-header-CFOLD{group}");
        let row = format!("unread-row-CFOLD{group}-{}.000000", 1_700_000_000 + group);
        let top = scroll_past(&mut rt, &head, above);
        if group == 4 {
            rt.update(|_, tx| tx.scroll_by_f64("unread-rows", None, Some(1.0e6)));
            settle(&mut rt);
        }
        for turn in ["folds", "opens"] {
            let mut last = rect(&rt, &head)[1];
            let start = last;
            assert!(start > top && start < 750.0, "the header shows: {start}");
            press(&mut rt, &head);
            let ys = tops(&mut rt, &head);
            let mut most = 0.0f32;
            for y in &ys {
                let y = y.unwrap_or_else(|| panic!("{turn} {group}: lost {ys:?}"));
                most = most.max((y - last).abs());
                last = y;
            }
            // In the middle the header stays; at the end it glides as the list shrinks.
            let bound = if group == 2 { 0.5 } else { 130.0 };
            assert!(most < bound, "{turn} {group} from {start}: {most} {ys:?}");
            settle(&mut rt);
            assert_eq!(has_key(&rt, &row), turn == "opens", "{turn} {group}");
        }
    }
}

/// Two clicks before the first frame is shown leave an open group as it was.
#[test]
fn a_second_click_before_the_first_frame_is_shown_changes_nothing() {
    let _motion = MOTION.read().unwrap_or_else(PoisonError::into_inner);
    let mut rt = long_unreads(3);
    let (head, next) = ("unread-header-CFOLD0", "unread-header-CFOLD1");
    let open = rect(&rt, next)[1];
    press(&mut rt, head);
    press(&mut rt, head);
    assert!((rect(&rt, next)[1] - open).abs() < 0.5, "snapped shut");
    let ys = tops(&mut rt, next);
    assert!(
        ys.iter().all(|y| (y.unwrap() - open).abs() < 0.5),
        "it moves: {ys:?}"
    );
    assert!(!has_key(&rt, "unread-body-CFOLD0"));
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

#[test]
fn reduce_motion_folds_an_unreads_group_at_once() {
    let _motion = MOTION.write().unwrap_or_else(PoisonError::into_inner);
    let mut rt = long_unreads(3);
    rt.set_system_reduced_motion(true);
    rt.frame(FRAME);
    let next = "unread-header-CFOLD1";
    let open = rect(&rt, next)[1];
    press(&mut rt, "unread-header-CFOLD0");
    rt.frame(FRAME);
    // The rows fade out in place (a fade keeps its time), then what follows is there at once.
    let mut last = open;
    let moves = tops(&mut rt, next)
        .into_iter()
        .filter(|y| {
            assert!(!has_key(&rt, "unread-body-CFOLD0"));
            let moved = (y.unwrap() - last).abs() > 0.5;
            last = y.unwrap();
            moved
        })
        .count();
    assert!(moves == 1 && open - last > 20.0, "{moves} {open} {last}");
    rt.set_system_reduced_motion(false);
    rt.frame(FRAME);
}
