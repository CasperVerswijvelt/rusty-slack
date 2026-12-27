//! A message's time: shown in the avatar column on hover, and written out in full in a tooltip.

use crate::support;
use rune::{ElementInfo, Runtime};
use rusty_slack::ui::State;
use slack_core::MessageRow;
use std::sync::Arc;
use support::{demo_runtime, hover, info, settle};

/// The elements on screen inside the row of message `ts`.
fn in_row(rt: &Runtime<State>, ts: &str) -> Vec<ElementInfo> {
    let line = info(rt, &format!("line-{ts}")).expect("the row");
    let inside = format!("{}/", line.path);
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside))
        .collect()
}

/// The newest drawn message that starts a group, or follows one.
fn shown(rt: &Runtime<State>, header: bool) -> Arc<MessageRow> {
    rt.state
        .view_state()
        .messages
        .iter()
        .rev()
        .find(|m| m.show_header == header && info(rt, &format!("line-{}", m.ts)).is_some())
        .expect("such a message shows")
        .clone()
}

/// The rects of the row and of each text in it.
fn layout(rt: &Runtime<State>, ts: &str) -> Vec<(String, [f32; 4])> {
    let row = info(rt, &format!("line-{ts}")).expect("the row").rect;
    let mut all = vec![(String::new(), row)];
    all.extend(
        in_row(rt, ts)
            .into_iter()
            .filter(|e| e.text.is_some() && e.key.as_deref() != Some("lead-time"))
            .map(|e| (e.text.unwrap_or_default(), e.rect)),
    );
    all
}

/// The tooltip of a pointer resting on `e`.
fn tooltip_on(rt: &mut Runtime<State>, e: &ElementInfo) -> Option<String> {
    let [x, y, w, h] = e.rect;
    rt.pointer_move(x + w / 2.0, y + h / 2.0);
    settle(rt);
    rt.help_tooltip().map(|t| t.0.to_string())
}

#[test]
fn a_grouped_row_shows_its_time_on_hover_and_nothing_moves() {
    let mut rt = demo_runtime();
    settle(&mut rt);
    let m = shown(&rt, false);
    let time = |rt: &Runtime<State>| {
        in_row(rt, &m.ts)
            .into_iter()
            .find(|e| e.key.as_deref() == Some("lead-time"))
    };
    assert!(time(&rt).is_none(), "no time at rest");
    let before = layout(&rt, &m.ts);

    hover(&mut rt, &format!("line-{}", m.ts));
    settle(&mut rt);
    let shown = time(&rt).expect("the time on hover");
    assert_eq!(shown.text.as_deref(), Some(m.lead_time()));
    // The hover adds the toolbar's own texts; what was there stays where it was.
    let after = layout(&rt, &m.ts);
    assert!(
        before.iter().all(|e| after.contains(e)),
        "{before:?} {after:?}"
    );
    let row = before[0].1;
    assert!(shown.rect[0] >= row[0], "{shown:?} starts inside {row:?}");
    let body_left = before[1..]
        .iter()
        .map(|(_, r)| r[0])
        .fold(f32::MAX, f32::min);
    assert!(
        shown.rect[0] + shown.rect[2] <= body_left,
        "left of the text"
    );

    assert_eq!(tooltip_on(&mut rt, &shown), Some(m.full_time.clone()));
}

#[test]
fn a_header_time_tells_the_full_date() {
    let mut rt = demo_runtime();
    settle(&mut rt);
    let m = shown(&rt, true);
    let time = in_row(&rt, &m.ts)
        .into_iter()
        .find(|e| e.text.as_deref() == Some(m.time_label.as_str()))
        .expect("the time");
    assert!(m.full_time.contains(" at "), "{}", m.full_time);
    assert_eq!(tooltip_on(&mut rt, &time), Some(m.full_time.clone()));
}
