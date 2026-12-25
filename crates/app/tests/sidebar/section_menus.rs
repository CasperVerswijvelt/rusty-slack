//! Arranging from the menus: move a section, its own sort and the sidebar's,
//! the emoji of a section in the dialog and the header, "Remove from section", and the menus by
//! keyboard. Headless, on the demo workspace (Starred, Projects, Channels, DMs).

use crate::support;
use rune::{ImageCache, Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Sort};
use std::sync::Arc;
use support::{
    demo_runtime_keys, focused_key, has_key, hover, info, press, settle, type_text, wait,
    wait_synced,
};

const STARRED: &str = "LDEMOSTAR";
const PROJECTS: &str = "LDEMOPROJ";
const CHANNELS: &str = "LDEMOCHAN";
const DMS: &str = "LDEMODMS";
const DESIGN: &str = "CDEMODSN";
const PICKER: &str = "emoji-picker";
const EMOJI_BUTTON: &str = "form-emoji";

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait_synced(&mut rt);
    rt
}

fn header(id: &str) -> String {
    format!("section-header-{id}")
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

fn submenu(rt: &mut Runtime<State>, key: &str) {
    hover(rt, key);
    settle(rt);
}

fn click(rt: &mut Runtime<State>, key: &str) {
    rt.click(key);
    settle(rt);
}

#[test]
fn header_menu_moves_the_section_and_stops_at_the_ends() {
    let mut rt = ready();
    let ids: Vec<String> = rt
        .state
        .view_state()
        .sections
        .iter()
        .map(|s| s.id.clone())
        .collect();

    right_click(&mut rt, &header(&ids[0]));
    assert!(info(&rt, "section-menu-up").unwrap().disabled);
    assert!(!info(&rt, "section-menu-down").unwrap().disabled);
    press(&mut rt, Key::Escape, Mods::NONE);

    right_click(&mut rt, &header(ids.last().unwrap()));
    assert!(info(&rt, "section-menu-down").unwrap().disabled);
    press(&mut rt, Key::Escape, Mods::NONE);

    let up = rt.state.view_state().section_step(PROJECTS, true).unwrap();
    right_click(&mut rt, &header(PROJECTS));
    click(&mut rt, "section-menu-up");
    assert_eq!(rt.state.sent_commands(), [up]);
}

#[test]
fn header_sort_is_the_sections_own() {
    let mut rt = ready();
    right_click(&mut rt, &header(PROJECTS));
    submenu(&mut rt, "section-menu-sort");
    for key in ["section-menu-sort-same", "section-menu-sort-alpha"] {
        assert!(has_key(&rt, key), "{key}");
    }
    click(&mut rt, "section-menu-sort-recent");
    wait(&mut rt, "own sort", |s| {
        s.view_state()
            .sections
            .iter()
            .any(|x| x.id == PROJECTS && x.sort == Some(Sort::Recent))
    });
    right_click(&mut rt, &header(PROJECTS));
    submenu(&mut rt, "section-menu-sort");
    click(&mut rt, "section-menu-sort-same");
    assert_eq!(
        rt.state.sent_commands(),
        [
            Command::SetSectionSort {
                section: PROJECTS.into(),
                sort: Some(Sort::Recent)
            },
            Command::SetSectionSort {
                section: PROJECTS.into(),
                sort: None
            },
        ]
    );
}

#[test]
fn manage_menu_sort_is_the_sidebars() {
    let mut rt = ready();
    click(&mut rt, "sidebar-manage");
    submenu(&mut rt, "manage-sort");
    assert!(!has_key(&rt, "manage-sort-same"));
    click(&mut rt, "manage-sort-recent");
    assert_eq!(rt.state.sent_commands(), [Command::SetSort(Sort::Recent)]);
}

#[test]
fn bulk_manage_needs_sections_that_can_be_edited() {
    let mut rt = ready();
    rt.state.edit_view(|v| v.sections_editable = false);
    rt.invalidate();
    settle(&mut rt);
    click(&mut rt, "sidebar-manage");
    assert!(info(&rt, "manage-bulk").unwrap().disabled);
    click(&mut rt, "manage-bulk");
    assert!(!has_key(&rt, "bulk-manage"));
}

/// Direct messages do not follow the sidebar's sort: no "Same as sidebar", the one in force is
/// ticked.
#[test]
fn direct_messages_have_two_sorts() {
    let mut rt = ready();
    let ticked = |rt: &Runtime<State>, label: &str| {
        let tree = rt.accessibility_tree();
        tree.nodes
            .iter()
            .any(|(_, n)| n.label() == Some(label) && format!("{:?}", n.toggled()) == "Some(True)")
    };
    let (alpha, recent) = ("Alphabetical", "Recent activity");
    right_click(&mut rt, &header(DMS));
    submenu(&mut rt, "section-menu-sort");
    assert!(!has_key(&rt, "section-menu-sort-same"));
    assert!(ticked(&rt, recent) && !ticked(&rt, alpha));
    click(&mut rt, "section-menu-sort-alpha");
    wait(&mut rt, "own sort", |s| {
        let mut sections = s.view_state().sections.iter();
        sections.any(|x| x.id == DMS && x.sort == Some(Sort::Alphabetical))
    });
    right_click(&mut rt, &header(DMS));
    submenu(&mut rt, "section-menu-sort");
    assert!(ticked(&rt, alpha) && !ticked(&rt, recent));
}

#[test]
fn create_dialog_sends_the_picked_emoji() {
    let mut rt = ready();
    right_click(&mut rt, &header(PROJECTS));
    click(&mut rt, "section-menu-new");
    assert!(!has_key(&rt, "form-emoji-remove"));
    click(&mut rt, EMOJI_BUTTON);
    assert!(has_key(&rt, PICKER));
    type_text(&mut rt, "books");
    settle(&mut rt);
    // The picker lies over the dialog: the click reaches its cell.
    click(&mut rt, "emoji-books");
    assert!(!has_key(&rt, PICKER));
    assert!(rt.state.form_open());
    // The focus is back in the name field.
    type_text(&mut rt, "Reading");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::CreateSection {
            name: "Reading".into(),
            emoji: "books".into(),
            channels: Vec::new()
        }]
    );
}

#[test]
fn escape_closes_the_picker_and_keeps_the_dialog() {
    let mut rt = ready();
    right_click(&mut rt, &header(PROJECTS));
    click(&mut rt, "section-menu-new");
    click(&mut rt, EMOJI_BUTTON);
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    assert!(!has_key(&rt, PICKER));
    assert!(rt.state.form_open());
}

fn with_emoji(rt: &mut Runtime<State>, name: &str) {
    let name = name.to_string();
    rt.state.edit_view(|v| {
        let s = v.sections.iter_mut().find(|s| s.id == PROJECTS).unwrap();
        s.emoji = Some(name);
    });
    rt.invalidate();
    settle(rt);
}

fn rename(rt: &mut Runtime<State>) {
    right_click(rt, &header(PROJECTS));
    click(rt, "section-menu-rename");
}

#[test]
fn rename_keeps_an_emoji_not_touched() {
    let mut rt = ready();
    with_emoji(&mut rt, "no-such-emoji");
    rename(&mut rt);
    type_text(&mut rt, " 2");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::RenameSection {
            id: PROJECTS.into(),
            name: "Projects 2".into(),
            emoji: "no-such-emoji".into(),
        }]
    );
}

#[test]
fn rename_can_remove_the_emoji() {
    let mut rt = ready();
    with_emoji(&mut rt, "books");
    rename(&mut rt);
    click(&mut rt, "form-emoji-remove");
    assert!(!has_key(&rt, "form-emoji-remove"));
    click(&mut rt, "form-submit");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::RenameSection {
            id: PROJECTS.into(),
            name: "Projects".into(),
            emoji: String::new(),
        }]
    );
}

#[test]
fn header_draws_the_emoji_in_the_icons_place() {
    let mut rt = ready();
    let glyph = format!("section-emoji-{PROJECTS}");
    assert!(!has_key(&rt, &glyph));
    with_emoji(&mut rt, "books");
    assert!(has_key(&rt, &glyph));
    // An unknown name draws the folder.
    with_emoji(&mut rt, "no-such-emoji");
    assert!(!has_key(&rt, &glyph));
}

#[test]
fn header_draws_a_custom_emoji() {
    let mut rt = ready();
    rt.state.set_image_cache(ImageCache::new(Arc::new(|| {})));
    // Through the dialog, so the emoji outlives core's later views.
    rename(&mut rt);
    click(&mut rt, EMOJI_BUTTON);
    type_text(&mut rt, "demo-dance");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    click(&mut rt, "form-submit");
    let image = format!("emoji-image-{PROJECTS}-demo-dance");
    for _ in 0..200 {
        if has_key(&rt, &image) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        rt.state.refresh();
        rt.invalidate();
        settle(&mut rt);
    }
    panic!("no image {image}");
}

#[test]
fn remove_from_section_sends_home() {
    let mut rt = ready();
    right_click(&mut rt, DESIGN);
    click(&mut rt, "row-menu-home");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::MoveHome {
            channels: vec![DESIGN.into()]
        }]
    );
}

#[test]
fn remove_from_section_only_for_custom_sections() {
    let mut rt = ready();
    for row in ["CDEMOGEN", "CDEMOANN"] {
        right_click(&mut rt, row);
        assert!(has_key(&rt, "row-menu-star"), "{row}: menu open");
        assert!(!has_key(&rt, "row-menu-home"), "{row}");
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
    }
}

/// Tab until `key` has the focus.
fn tab_to(rt: &mut Runtime<State>, key: &str) {
    for _ in 0..200 {
        if focused_key(rt).as_deref() == Some(key) {
            return;
        }
        press(rt, Key::Tab, Mods::NONE);
    }
    panic!("{key} never focused");
}

#[test]
fn shift_f10_and_the_menu_key_open_the_menus() {
    let mut rt = ready();
    for key in [header(STARRED), header(CHANNELS)] {
        tab_to(&mut rt, &key);
        press(&mut rt, Key::Function(10), Mods::SHIFT);
        settle(&mut rt);
        assert!(has_key(&rt, "section-menu-new"), "{key}");
        press(&mut rt, Key::Escape, Mods::NONE);
        settle(&mut rt);
    }
    tab_to(&mut rt, DESIGN);
    press(&mut rt, Key::ContextMenu, Mods::NONE);
    settle(&mut rt);
    assert!(has_key(&rt, "row-menu-home"));
}

fn dm_vip(rt: &Runtime<State>, id: &str) -> bool {
    let mut rows = rt.state.view_state().sections.iter().flat_map(|s| &s.rows);
    rows.any(|r| r.id == id && r.vip)
}

#[test]
fn a_dm_rows_menu_adds_and_removes_a_vip() {
    let mut rt = ready();
    // Barbara: nothing unread, so the row stays where it is.
    let dm = "DDEMO3";
    right_click(&mut rt, DESIGN);
    assert!(!has_key(&rt, "row-menu-vip"), "not on a channel");
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    for (label, vip) in [("Add to VIPs", true), ("Remove from VIPs", false)] {
        rt.update(|_, tx| tx.scroll_into_view(dm.to_string()));
        settle(&mut rt);
        right_click(&mut rt, dm);
        let item = info(&rt, "row-menu-vip").expect("the item");
        assert_eq!(item.accessible_name.as_deref(), Some(label));
        click(&mut rt, "row-menu-vip");
        wait(&mut rt, label, move |s| {
            let mut rows = s.view_state().sections.iter().flat_map(|x| &x.rows);
            rows.any(|r| r.id == dm && r.vip == vip)
        });
        assert_eq!(dm_vip(&rt, dm), vip);
    }
    support::lock_vips(&mut rt.state);
    rt.invalidate();
    right_click(&mut rt, dm);
    assert!(has_key(&rt, "row-menu-mute"));
    assert!(!has_key(&rt, "row-menu-vip"));
}
