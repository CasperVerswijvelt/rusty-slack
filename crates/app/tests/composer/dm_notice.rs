//! The notice above the box of a DM: it comes and goes without covering or moving a message, is
//! there at once when it opens with its DM, and is said once.

use crate::support;
use rune::Runtime;
use rune::a11y::Role;
use rusty_slack::ui::State;
use slack_core::{DmNotice, NoticeIcon};
use support::{demo_runtime, info, message_rows, settle, step, wait, wait_synced};

const PAUSED: &str = "Mia has paused notifications until 17:00";
/// Demo DMs: paused for some hours, and an away status with an end.
const PAUSED_DM: &str = "DDEMO6";
const AWAY_DM: &str = "DDEMO5";

fn key(text: &str) -> String {
    format!("dm-notice-{text}")
}

/// The wake-up that brings the view with `notice`.
fn lands(rt: &mut Runtime<State>, notice: Option<&str>) {
    let mut view = rt.state.view_state().clone();
    view.dm_notice = notice.map(|text| DmNotice {
        icon: NoticeIcon::Paused,
        text: text.into(),
    });
    rt.update(|s, tx| s.wake_with(view, tx));
}

fn edges(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    (r[1], r[1] + r[3])
}

fn newest_bottom(rt: &Runtime<State>) -> f32 {
    let rows = message_rows(rt).into_iter().map(|(_, r)| r[1] + r[3]);
    rows.fold(0.0, f32::max)
}

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime();
    wait_synced(&mut rt);
    rt
}

#[test]
fn at_the_bottom_the_newest_message_stays_above_the_notice() {
    let mut rt = ready();
    let (rest, box_rest) = (newest_bottom(&rt), edges(&rt, "composer"));
    lands(&mut rt, Some(PAUSED));
    let mut last = rest;
    for _ in 0..30 {
        step(&mut rt, 1.0 / 60.0);
        let now = newest_bottom(&rt);
        assert!(now <= last + 0.5, "it only rises: {last} to {now}");
        last = now;
    }
    settle(&mut rt);
    let (top, bottom) = edges(&rt, &key(PAUSED));
    assert!(newest_bottom(&rt) <= top, "covered");
    assert!(bottom <= edges(&rt, "composer").0 + 0.5);
    assert_eq!(edges(&rt, "composer"), box_rest, "the box stays");
    lands(&mut rt, None);
    settle(&mut rt);
    assert!(info(&rt, &key(PAUSED)).is_none());
    assert!((newest_bottom(&rt) - rest).abs() < 0.5);
}

#[test]
fn scrolled_up_no_row_moves() {
    let mut rt = ready();
    for _ in 0..3 {
        rt.wheel(600.0, 300.0, 120.0);
        settle(&mut rt);
    }
    let rows = message_rows(&rt);
    assert!(newest_bottom(&rt) > edges(&rt, "composer").1, "scrolled up");
    for notice in [Some(PAUSED), None] {
        lands(&mut rt, notice);
        for _ in 0..30 {
            step(&mut rt, 1.0 / 60.0);
            for (ts, r) in &rows {
                let now = info(&rt, ts).map(|i| i.rect[1]);
                assert!(now.is_none_or(|y| (y - r[1]).abs() < 0.5), "{ts} moved");
            }
        }
        settle(&mut rt);
    }
}

#[test]
fn a_notice_known_as_the_dm_opens_is_there_in_the_first_frame() {
    let mut rt = ready();
    rt.state.open_channel(AWAY_DM);
    support::wait_state(&mut rt.state, "the away DM", |s| {
        s.view_state().selected.as_deref() == Some(AWAY_DM)
    });
    let notice = rt.state.view_state().dm_notice.clone();
    let notice = notice.expect("in the view that opens the DM");
    assert!(notice.text.contains("Out sick"), "{}", notice.text);
    rt.invalidate();
    step(&mut rt, 0.0);
    let first = edges(&rt, &key(&notice.text));
    settle(&mut rt);
    assert_eq!(first, edges(&rt, &key(&notice.text)));
}

#[test]
fn each_notice_is_said_once_per_opening() {
    let mut rt = ready();
    let said = |rt: &mut Runtime<State>, notice| {
        rt.take_announcements();
        lands(rt, notice);
        rt.frame(0.0);
        let said = rt.take_announcements().into_iter().map(|a| a.0);
        said.filter(|t| t == PAUSED).count()
    };
    assert_eq!(said(&mut rt, Some(PAUSED)), 1);
    assert_eq!(said(&mut rt, Some(PAUSED)), 0, "drawn again");
    assert_eq!(said(&mut rt, None), 0);
    assert_eq!(said(&mut rt, Some(PAUSED)), 0, "back in the same opening");
    let open = |rt: &mut Runtime<State>, id: &str| {
        rt.state.open_channel(id);
        let id = id.to_string();
        wait(rt, "the conversation", |s| {
            s.view_state().selected.as_deref() == Some(&id)
        });
        rt.update(|s, tx| s.wake_refresh(tx, false));
    };
    open(&mut rt, "CDEMORND");
    open(&mut rt, "CDEMOGEN");
    assert_eq!(said(&mut rt, Some(PAUSED)), 1, "opened anew");
}

#[test]
fn a_pause_read_after_opening_shows_with_its_words_as_the_label() {
    let mut rt = ready();
    rt.state.open_channel(PAUSED_DM);
    wait(&mut rt, "the pause", |s| s.view_state().dm_notice.is_some());
    let text = rt.state.view_state().dm_notice.clone().unwrap().text;
    assert!(text.contains("has paused notifications until"), "{text}");
    let tree = rt.accessibility_tree();
    let mut nodes = tree.nodes.iter().map(|(_, n)| n);
    assert!(nodes.any(|n| n.role() == Role::Note && n.label() == Some(text.as_str())));
}
