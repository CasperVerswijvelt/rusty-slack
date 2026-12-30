//! Scenes of the sidebar: sections, filters, row and header menus.

use super::*;

/// The demo sidebar once Slack's sections are in: Starred, Projects, Channels, Direct messages.
pub fn sections_ready(rt: &mut Runtime<State>) {
    wait(rt, "the sections", |s| s.view_state().sections_editable);
}

pub fn sidebar_sections(rt: &mut Runtime<State>) {
    sections_ready(rt);
}

/// The Manage menu with its Filter submenu open.
pub fn sidebar_manage_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.click("sidebar-manage");
    rt.frame(1.0 / 60.0);
    hover_key(rt, "manage-filter");
}

/// The whole sidebar filtered from the Manage menu.
fn filtered(rt: &mut Runtime<State>, item: &str, show: slack_core::Show) {
    sidebar_manage_menu(rt);
    rt.click(item);
    wait(rt, "the filter", |s| s.view_state().show == show);
    rt.pointer_move(700.0, 400.0);
}

pub fn sidebar_unreads(rt: &mut Runtime<State>) {
    filtered(rt, "manage-filter-unreads", slack_core::Show::Unreads);
}

/// Mentions only: some sections keep just their header.
pub fn sidebar_mentions(rt: &mut Runtime<State>) {
    filtered(rt, "manage-filter-mentions", slack_core::Show::Mentions);
}

/// The end of the list, where the demo's group messages quiet for months are.
pub fn sidebar_quiet(rt: &mut Runtime<State>) {
    sections_ready(rt);
    scroll_sidebar_to_end(rt);
}

/// Active only: of those, the plainly idle one is gone.
pub fn sidebar_active(rt: &mut Runtime<State>) {
    filtered(rt, "manage-filter-active", slack_core::Show::Active);
    scroll_sidebar_to_end(rt);
}

fn scroll_sidebar_to_end(rt: &mut Runtime<State>) {
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    let max = rt.scroll_max_f64("sidebar-rows").expect("the list").1;
    rt.update(|_, tx| tx.scroll_to_instant("sidebar-rows", 0.0, max as f32));
}

/// The Filter submenu of the Channels header, which shows its own filter.
pub fn sidebar_section_filter(rt: &mut Runtime<State>) {
    sections_ready(rt);
    let open = |rt: &mut Runtime<State>| {
        right_click(rt, "section-header-LDEMOCHAN");
        hover_key(rt, "section-menu-filter");
    };
    open(rt);
    rt.click("section-menu-filter-unreads");
    wait(rt, "the filter", |s| {
        let mut sections = s.view_state().sections.iter();
        sections.any(|x| x.show == Some(slack_core::Show::Unreads))
    });
    open(rt);
}

/// The narrowest sidebar with a long workspace name.
pub fn sidebar_narrow(rt: &mut Runtime<State>) {
    sections_ready(rt);
    let (x, y) = center(rt, "sidebar-grip");
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x - 2000.0, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(x - 2000.0, y);
    rt.state
        .edit_view(|v| v.workspace_name = "Northwind Research and Development".into());
}

/// Projects collapsed: its read row hides, the unread ones stay.
pub fn sidebar_collapsed(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.click("section-header-LDEMOPROJ");
    wait(rt, "the collapse", |s| {
        s.view_state().sections.iter().any(|x| x.collapsed)
    });
}

pub fn right_click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
}

pub fn hover_key(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = center(rt, key);
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
}

/// The row menu of a read channel, its Move to submenu open.
pub fn sidebar_row_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "CDEMOANN");
    hover_key(rt, "row-menu-move");
}

/// The row menu of a channel, its Notifications submenu open.
pub fn sidebar_row_menu_notifications(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "CDEMOANN");
    hover_key(rt, "row-menu-notifications");
}

/// The row menu of a DM low in the sidebar, its Copy submenu open.
pub fn sidebar_row_menu_dm(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "DDEMO2");
    hover_key(rt, "row-menu-copy");
}

/// The header menu of Channels, its Sort submenu open.
pub fn sidebar_header_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "section-header-LDEMOCHAN");
    hover_key(rt, "section-menu-sort");
}

/// The header's More of a channel, which has the row menu's items.
pub fn header_more_menu(rt: &mut Runtime<State>) {
    sections_ready(rt);
    rt.click("header-kebab");
}

pub fn create_section_modal(rt: &mut Runtime<State>) {
    sections_ready(rt);
    right_click(rt, "section-header-LDEMOCHAN");
    rt.click("section-menu-new");
    rt.frame(1.0 / 60.0);
    type_text(rt, "Reading list");
}
