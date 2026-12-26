//! What a screen reader hears of the side views' rows, and the keys to a row's actions.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::{self, State};
use support::{
    click, demo_runtime_keys, focused_key, has_key, info, press, settle, wait, wait_synced,
};

const GENERAL: &str = "CDEMOGEN";

fn runtime() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    rt.poll = Some(ui::poll);
    wait_synced(&mut rt);
    rt
}

fn name(rt: &Runtime<State>, key: &str) -> String {
    info(rt, key).and_then(|e| e.label).unwrap_or_default()
}

/// Tab until `key` has the focus.
fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..300 {
        press(rt, Key::Tab, Mods::NONE);
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
    }
    panic!("Tab never reaches {key}");
}

#[test]
fn a_drafts_row_says_its_text_and_tab_reaches_its_actions_named_with_it() {
    let mut rt = runtime();
    click(&mut rt, "top-drafts");
    wait(&mut rt, "the drafts", |s| {
        let view = s.view_state().view.as_ref();
        view.is_some_and(|d| d.drafts().len() >= 3)
    });
    let rows = rt.state.view_state().view.as_ref().unwrap().drafts();
    let row = rows
        .iter()
        .find(|r| r.channel.as_deref() == Some(GENERAL))
        .expect("a draft in #general");
    let (key, words) = (row.key.clone(), row.text.clone());
    let said = name(&rt, &format!("draft-open-{key}"));
    assert!(said.contains("#general") && said.contains(&words), "{said}");
    for (what, verb) in [("edit", "Edit"), ("send", "Send"), ("delete", "Delete")] {
        let button = format!("draft-{what}-{key}");
        tab_to(&mut rt, &button);
        assert_eq!(name(&rt, &button), format!("{verb} draft to #general"));
    }
}

#[test]
fn a_dm_row_says_its_preview_and_the_open_one_is_selected() {
    let mut rt = runtime();
    rt.click("rail-tile-DMs");
    wait(&mut rt, "the DMs", |s| {
        s.view_state()
            .side
            .as_ref()
            .is_some_and(|d| !d.dms().is_empty())
    });
    let row = rt.state.view_state().side.as_ref().unwrap().dms()[0].clone();
    let key = format!("dm-row-{}", row.id);
    assert!(has_key(&rt, &key));
    let said = name(&rt, &key);
    assert!(
        said.contains(&row.name) && said.contains(row.preview.trim_end_matches('.')),
        "{said}"
    );
    click(&mut rt, &key);
    let id = row.id.clone();
    wait(&mut rt, "the DM", move |s| {
        s.view_state().selected.as_deref() == Some(id.as_str())
    });
    settle(&mut rt);
    let said = name(&rt, &key);
    let nodes = rt.accessibility_tree().nodes;
    let node = nodes
        .iter()
        .find(|(_, n)| n.label() == Some(said.as_str()))
        .expect("the row's node");
    assert_eq!(node.1.is_selected(), Some(true));
}
