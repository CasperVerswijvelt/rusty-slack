//! Sidebar organisation (phase 5 T8b): section headers, the row and header menus, the section
//! forms, the top group. Headless, on the demo workspace (Starred, Projects, Channels, DMs).

mod support;
use rune::{Key, Mods, PhysicalInput, Runtime};
use rusty_slack::ui::State;
use slack_core::{Command, Sort};
use support::{demo_runtime_keys, has_key, has_text, hover, info, press, settle, type_text, wait};

const PROJECTS: &str = "LDEMOPROJ";
/// Projects rows: design (read), engineering (unread), random (mentions).
const DESIGN: &str = "CDEMODSN";
const ENGINEERING: &str = "CDEMOENG";

fn ready() -> Runtime<State> {
    let mut rt = demo_runtime_keys();
    wait(&mut rt, "sections", |s| s.view_state().sections_editable);
    rt
}

fn centre(rt: &Runtime<State>, key: &str) -> (f32, f32) {
    let r = info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect;
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = centre(rt, key);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    settle(rt);
}

/// A click with Option held.
fn option_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = centre(rt, key);
    rt.physical_input(PhysicalInput::Modifiers(Mods::ALT));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.physical_input(PhysicalInput::Modifiers(Mods::NONE));
    rt.frame(1.0 / 60.0);
}

fn header(id: &str) -> String {
    format!("section-header-{id}")
}

fn collapsed(rt: &mut Runtime<State>, id: &'static str, want: bool) {
    wait(rt, "collapse state", move |s| {
        s.view_state()
            .sections
            .iter()
            .any(|x| x.id == id && x.collapsed == want)
    });
}

#[test]
fn section_header_click_collapses() {
    let mut rt = ready();
    assert!(has_key(&rt, DESIGN));
    rt.click(&header(PROJECTS));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::SetCollapsed {
            section: PROJECTS.into(),
            collapsed: true
        }]
    );
    collapsed(&mut rt, PROJECTS, true);
    assert!(!has_key(&rt, DESIGN), "a read row hides");
    // A second click expands it again.
    rt.click(&header(PROJECTS));
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::SetCollapsed {
            section: PROJECTS.into(),
            collapsed: false
        })
    );
    collapsed(&mut rt, PROJECTS, false);
    assert!(has_key(&rt, DESIGN));
}

#[test]
fn option_click_collapses_all() {
    let mut rt = ready();
    option_click(&mut rt, &header(PROJECTS));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::SetAllCollapsed(true)],
        "Option held: collapse all, not just this one"
    );
    wait(&mut rt, "all collapsed", |s| {
        s.view_state().sections.iter().all(|x| x.collapsed)
    });
    // Option-click on a collapsed header expands all.
    option_click(&mut rt, &header(PROJECTS));
    assert_eq!(
        rt.state.sent_commands().last(),
        Some(&Command::SetAllCollapsed(false))
    );
}

#[test]
fn collapsed_section_keeps_unread_row() {
    let mut rt = ready();
    rt.click(&header(PROJECTS));
    collapsed(&mut rt, PROJECTS, true);
    assert!(has_key(&rt, ENGINEERING), "an unread row stays");
    assert!(has_key(&rt, "CDEMORND"), "a row with mentions stays");
    assert!(!has_key(&rt, DESIGN));
}

#[test]
fn row_menu_star_moves_row() {
    let mut rt = ready();
    right_click(&mut rt, DESIGN);
    assert!(has_key(&rt, "row-menu-star"));
    assert!(has_key(&rt, "row-menu-move"));
    rt.click("row-menu-star");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::SetStarred {
            channel: DESIGN.into(),
            starred: true
        }]
    );
    assert!(!rt.state.menu_open());
    wait(&mut rt, "starred", |s| {
        s.view_state()
            .sections
            .iter()
            .any(|x| x.title == "Starred" && x.rows.iter().any(|r| r.id == DESIGN))
    });
    // A starred row offers Unstar.
    right_click(&mut rt, DESIGN);
    assert!(has_text(&rt, "Unstar channel"));
}

#[test]
fn row_menu_move_to_lists_other_sections_and_moves() {
    let mut rt = ready();
    right_click(&mut rt, "CDEMOANN");
    hover(&mut rt, "row-menu-move");
    settle(&mut rt);
    assert!(has_key(&rt, &format!("row-menu-section-{PROJECTS}")));
    assert!(
        !has_key(&rt, "row-menu-section-LDEMOCHAN"),
        "not its own section"
    );
    rt.click(&format!("row-menu-section-{PROJECTS}"));
    assert_eq!(
        rt.state.sent_commands(),
        [Command::MoveToSection {
            channel: "CDEMOANN".into(),
            section: PROJECTS.into()
        }]
    );
}

#[test]
fn row_menu_mark_read_only_when_unread() {
    let mut rt = ready();
    right_click(&mut rt, DESIGN);
    assert!(!has_key(&rt, "row-menu-read"));
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);
    right_click(&mut rt, ENGINEERING);
    rt.click("row-menu-read");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::MarkRead {
            channel: ENGINEERING.into()
        }]
    );
}

#[test]
fn row_menu_move_to_new_section_opens_form_with_channel() {
    let mut rt = ready();
    right_click(&mut rt, DESIGN);
    hover(&mut rt, "row-menu-move");
    settle(&mut rt);
    rt.click("row-menu-new-section");
    settle(&mut rt);
    assert!(rt.state.form_open() && has_key(&rt, "form-modal"));
    assert!(rt.state.sent_commands().is_empty());
    type_text(&mut rt, "Ops");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::CreateSection {
            name: "Ops".into(),
            with_channel: Some(DESIGN.into())
        }]
    );
    assert!(!rt.state.form_open());
}

#[test]
fn new_section_modal_creates() {
    let mut rt = ready();
    right_click(&mut rt, &header(PROJECTS));
    rt.click("section-menu-new");
    settle(&mut rt);
    assert!(rt.state.form_open());
    assert_eq!(rt.state.form_field_text(), "");
    type_text(&mut rt, "  Ops ");
    rt.click("form-submit");
    settle(&mut rt);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::CreateSection {
            name: "Ops".into(),
            with_channel: None
        }]
    );
    assert!(!rt.state.form_open());
    wait(&mut rt, "new section", |s| {
        s.view_state().sections.iter().any(|x| x.title == "Ops")
    });
}

#[test]
fn rename_section_prefilled_and_sends() {
    let mut rt = ready();
    right_click(&mut rt, &header(PROJECTS));
    rt.click("section-menu-rename");
    settle(&mut rt);
    assert_eq!(rt.state.form_field_text(), "Projects");
    type_text(&mut rt, " 2");
    press(&mut rt, Key::Enter, Mods::NONE);
    settle(&mut rt);
    assert_eq!(
        rt.state.sent_commands(),
        [Command::RenameSection {
            id: PROJECTS.into(),
            name: "Projects 2".into()
        }]
    );
    assert!(!rt.state.form_open());
}

#[test]
fn delete_section_confirms() {
    let mut rt = ready();
    right_click(&mut rt, &header(PROJECTS));
    rt.click("section-menu-delete");
    settle(&mut rt);
    assert!(has_key(&rt, "section-delete-confirm"));
    assert!(has_text(&rt, "Delete this section?"));
    assert!(rt.state.sent_commands().is_empty(), "asks first");
    rt.click("section-delete-confirm-cancel");
    settle(&mut rt);
    assert!(rt.state.sent_commands().is_empty());
    assert!(!has_key(&rt, "section-delete-confirm"));

    right_click(&mut rt, &header(PROJECTS));
    rt.click("section-menu-delete");
    settle(&mut rt);
    rt.click("section-delete-confirm-delete");
    assert_eq!(
        rt.state.sent_commands(),
        [Command::DeleteSection {
            id: PROJECTS.into()
        }]
    );
}

#[test]
fn built_in_header_menu_has_no_rename_or_delete() {
    let mut rt = ready();
    right_click(&mut rt, &header("LDEMOCHAN"));
    assert!(has_key(&rt, "section-menu-new"));
    assert!(!has_key(&rt, "section-menu-rename") && !has_key(&rt, "section-menu-delete"));
}

#[test]
fn sort_menu_sends_sort() {
    let mut rt = ready();
    right_click(&mut rt, &header("LDEMOCHAN"));
    hover(&mut rt, "section-menu-sort");
    settle(&mut rt);
    assert!(has_key(&rt, "section-menu-sort-alpha") && has_key(&rt, "section-menu-sort-recent"));
    rt.click("section-menu-sort-recent");
    assert_eq!(rt.state.sent_commands(), [Command::SetSort(Sort::Recent)]);
}

#[test]
fn header_menu_collapse_all() {
    let mut rt = ready();
    right_click(&mut rt, &header("LDEMOCHAN"));
    assert!(has_text(&rt, "Collapse all sections"));
    rt.click("section-menu-collapse");
    assert_eq!(rt.state.sent_commands(), [Command::SetAllCollapsed(true)]);
}

#[test]
fn fallback_disables_section_items() {
    let mut rt = ready();
    rt.state.edit_view(|v| v.sections_editable = false);
    rt.invalidate();
    settle(&mut rt);
    right_click(&mut rt, DESIGN);
    for key in ["row-menu-star", "row-menu-move"] {
        assert!(info(&rt, key).unwrap().disabled, "{key} is disabled");
    }
    rt.click("row-menu-star");
    rt.click("row-menu-move");
    settle(&mut rt);
    assert!(!has_key(&rt, "row-menu-new-section"));
    assert!(rt.state.sent_commands().is_empty());
    press(&mut rt, Key::Escape, Mods::NONE);
    settle(&mut rt);

    right_click(&mut rt, &header("LDEMOCHAN"));
    assert!(info(&rt, "section-menu-new").unwrap().disabled);
    // Sort and collapse work in fallback.
    assert!(!info(&rt, "section-menu-sort").unwrap().disabled);
    assert!(!info(&rt, "section-menu-collapse").unwrap().disabled);
}

/// Unreads and Threads open their views (T9); Later waits for its view (T11).
#[test]
fn top_later_disabled_until_its_view() {
    let mut rt = ready();
    for key in ["top-unreads", "top-threads"] {
        assert!(!info(&rt, key).unwrap_or_else(|| panic!("{key}")).disabled);
    }
    assert!(info(&rt, "top-later").unwrap().disabled);
    rt.click("top-later");
    assert!(rt.state.sent_commands().is_empty());
}

#[test]
fn header_opens_workspace_menu_and_compose_is_disabled() {
    let mut rt = ready();
    assert!(info(&rt, "sidebar-compose").unwrap().disabled);
    rt.click("workspace-header");
    settle(&mut rt);
    assert!(has_key(&rt, "workspace-menu"));
}
