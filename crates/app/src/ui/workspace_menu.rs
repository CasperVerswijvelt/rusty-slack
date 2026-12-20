//! The workspace menu: a small popover beside the active tile with the workspace's name and
//! address, "Sign in again" when Slack ended its session, and "Sign out of <name>". It appears at
//! once and fades out over `Motion::SHORT`.

use super::{State, clickable::clickable, profile, rail::tile_key, switcher::appear_now, theme::*};
use rune::{Color, El, TextStyle, Tx, col, row, text};
use rune_kit::{FloatingPlacement, Placement};

fn set_status(s: &mut State, tx: &mut Tx) {
    s.ws_menu = false;
    s.open_status_modal(tx);
}

fn clear_status(s: &mut State, _: &mut Tx) {
    s.ws_menu = false;
    s.command(slack_core::Command::ClearStatus);
}

/// "Set a status"; with one set, the status (opens the modal) and "Clear status".
fn status_items(
    s: &State,
    item: &impl Fn(&str, String, Color, Option<fn(&mut State, &mut Tx)>) -> El,
    t: &Theme,
) -> Vec<El> {
    let Some(st) = &s.view_state().self_status else {
        return vec![item(
            "workspace-menu-status",
            "Set a status".into(),
            t.text_strong,
            Some(set_status),
        )];
    };
    let mut label = st.text.clone();
    if !st.until_label.is_empty() {
        label = format!("{label} · {}", st.until_label);
    }
    let current = clickable(
        row()
            .key("workspace-menu-status")
            .role("menuitem")
            .w_full()
            .h(MENU_ITEM_H)
            .px(MENU_ITEM_PAD_X)
            .gap(z(6.0))
            .radius(MENU_ITEM_RADIUS)
            .center_y()
            .children(
                st.emoji
                    .as_ref()
                    .map(|e| profile::status_chip(s, e, "workspace-menu-status-emoji".into(), t)),
            )
            .child(
                text(label)
                    .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                    .color(t.text_strong)
                    .truncate(),
            ),
        t.hover_pane,
        Some(set_status as fn(&mut State, &mut Tx)),
    );
    vec![
        current,
        item(
            "workspace-menu-clear-status",
            "Clear status".into(),
            t.text_strong,
            Some(clear_status),
        ),
    ]
}

fn sign_in_again(s: &mut State, _: &mut Tx) {
    s.ws_menu = false;
    s.add_workspace();
}

/// The menu of the active workspace, while it is open.
pub(super) fn popover(s: &State, t: &Theme) -> Option<El> {
    if !s.ws_menu {
        return None;
    }
    let v = s.view_state();
    let name = v.workspace_name.clone();
    let item = |key: &str, label: String, color, action: Option<fn(&mut State, &mut Tx)>| {
        clickable(
            row()
                .key(key.to_string())
                .role("menuitem")
                .w_full()
                .h(MENU_ITEM_H)
                .px(MENU_ITEM_PAD_X)
                .radius(MENU_ITEM_RADIUS)
                .center_y()
                .child(
                    text(label)
                        .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                        .color(color),
                ),
            t.hover_pane,
            action,
        )
    };
    let mut surface = col()
        .key("workspace-menu")
        .role("menu")
        .min_w(WORKSPACE_MENU_MIN_W)
        .padding(MENU_PAD)
        .radius(MENU_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .child(
            col()
                .key("workspace-menu-header")
                .w_full()
                .px(MENU_ITEM_PAD_X)
                .py(z(6.0))
                .child(
                    text(name.clone())
                        .font(TextStyle::new(SIDEBAR_FONT, 700.0))
                        .color(t.text_strong),
                )
                .child(
                    text(v.workspace_url.clone())
                        .font(TextStyle::new(SIDEBAR_FONT - z(1.0), 400.0))
                        .color(t.text_secondary),
                ),
        );
    if s.view_state().status.session_ended() {
        let add = s
            .can_add_workspace()
            .then_some(sign_in_again as fn(&mut State, &mut Tx));
        surface = surface.child(item(
            "workspace-menu-signin",
            "Sign in again".into(),
            t.text_strong,
            add,
        ));
    }
    surface = surface.children(status_items(s, &item, t));
    surface = surface
        .child(item(
            "workspace-menu-signout",
            format!("Sign out of {name}"),
            t.danger,
            Some(State::ask_sign_out),
        ))
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.ws_menu = false);
    let tile = tile_key(&v.team_id);
    let placed = FloatingPlacement::new(Placement::RightStart)
        .gap(MENU_GAP)
        .apply(surface, &tile);
    Some(appear_now(placed))
}
