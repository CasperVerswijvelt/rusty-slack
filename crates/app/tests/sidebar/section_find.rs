//! "Find in section": the header's magnifier and menu item, on the demo workspace.

use crate::support;
use rune::{Key, Mods};
use support::{
    demo_runtime_keys, focused_key, has_key, press, settle, type_text, wait, wait_synced,
};

const PROJECTS: &str = "LDEMOPROJ";
const DESIGN: &str = "CDEMODSN";

#[test]
fn finds_a_folded_away_channel_and_gives_the_focus_back() {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    let header = format!("section-header-{PROJECTS}");
    // Folded: the read channels are out of sight.
    rt.click(&header);
    settle(&mut rt);

    rt.click(&format!("section-find-{PROJECTS}"));
    settle(&mut rt);
    type_text(&mut rt, "design");
    settle(&mut rt);
    press(&mut rt, Key::Enter, Mods::NONE);
    wait(&mut rt, "the channel", |s| {
        s.view_state().selected.as_deref() == Some(DESIGN)
    });
    assert!(!has_key(&rt, "section-find"));

    // By keys, from the header's menu: Esc gives the header the focus back.
    support::arrow_to(&mut rt, "/sidebar-rows/", &header);
    press(&mut rt, Key::ContextMenu, Mods::NONE);
    settle(&mut rt);
    // Past Rename and Delete.
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Down, Mods::NONE);
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "section-find"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, "section-find"));
    assert!(focused_key(&rt).is_some_and(|k| k.ends_with(&header)));
}
