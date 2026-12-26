//! What the composer's small controls and upload tiles tell a screen reader.

use crate::support;
use rune::Runtime;
use rusty_slack::ui::State;
use slack_core::{FileClass, PendingFileRow, PendingStrip, composer_key};
use std::collections::HashMap;
use std::sync::Arc;
use support::{demo_runtime, info, settle, type_text, wait};

/// `checked` of the element `key`, as a reader gets it.
fn pressed(rt: &Runtime<State>, key: &str) -> String {
    let label = info(rt, key).expect(key).label.expect(key);
    let tree = rt.accessibility_tree();
    let found = tree
        .nodes
        .iter()
        .find(|(_, n)| n.label() == Some(label.as_str()));
    format!("{:?}", found.expect(key).1.toggled())
}

#[test]
fn formatting_buttons_say_pressed_and_aa_says_expanded() {
    let mut rt = demo_runtime();
    type_text(&mut rt, "hello");
    assert_eq!(pressed(&rt, "format-bold"), "Some(False)");
    rt.click("format-bold");
    settle(&mut rt);
    assert_eq!(pressed(&rt, "format-bold"), "Some(True)");
    assert_eq!(pressed(&rt, "format-italic"), "Some(False)");

    let aa = |rt: &Runtime<State>| info(rt, "composer-aa").expect("Aa").expanded;
    assert_eq!(aa(&rt), Some(true));
    rt.click("composer-aa");
    settle(&mut rt);
    assert_eq!(aa(&rt), Some(false));
}

fn pend(rt: &mut Runtime<State>, progress: Option<f32>, failed: Option<&str>) {
    let file = PendingFileRow {
        local_id: 7,
        name: "plan.pdf".into(),
        title: "plan.pdf".into(),
        alt: None,
        can_edit: true,
        can_describe: false,
        can_move: false,
        size_label: "12 KB".into(),
        kind_label: "PDF".into(),
        class: FileClass::Pdf,
        preview: None,
        progress,
        failed: failed.map(Into::into),
        completing: false,
    };
    let strip = PendingStrip {
        files: vec![file],
        gifs: Vec::new(),
        sending: false,
        can_send_files: failed.is_none(),
    };
    let mut v = rt.state.view_state().clone();
    v.pending_files = Arc::new(HashMap::from([(composer_key("CDEMOGEN", None), strip)]));
    rt.state.publish_view(Arc::new(v));
    rt.invalidate();
    settle(rt);
}

#[test]
fn an_upload_tile_says_its_state_and_its_bar_is_a_progressbar() {
    let mut rt = demo_runtime();
    rt.click("CDEMOGEN");
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some("CDEMOGEN")
    });
    settle(&mut rt);
    let name = |rt: &Runtime<State>| info(rt, "pending-7").expect("the tile").label;

    pend(&mut rt, Some(0.4), None);
    assert_eq!(name(&rt).as_deref(), Some("plan.pdf, uploading, 40%"));
    let bar = info(&rt, "pending-7-bar").expect("the bar");
    assert_eq!(bar.role, "progressbar");
    let tree = rt.accessibility_tree();
    let value = tree
        .nodes
        .iter()
        .find_map(|(_, n)| (n.label() == bar.label.as_deref()).then(|| n.numeric_value())?);
    assert_eq!(value.map(|v| (v * 100.0).round()), Some(40.0));

    pend(&mut rt, None, Some("The file could not be read."));
    assert_eq!(name(&rt).as_deref(), Some("plan.pdf, upload failed"));
}
