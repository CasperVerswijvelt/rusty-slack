//! The workspace menu: a small popover beside the active tile with the workspace's name and
//! address, "Sign in again" when Slack ended its session, and "Sign out of <name>". It appears at
//! once and fades out over `Motion::SHORT`.

use super::{
    State, avatar,
    clickable::clickable,
    menu::{Anchor, Item, Menu},
    profile,
    rail::tile_key,
    switcher::appear_now,
    theme::*,
};
use rune::{Color, El, TextStyle, Tx, col, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{Availability, Command, Presence};

/// The pause menu's width.
const PAUSE_MENU_W: f32 = 220.0;

fn set_status(s: &mut State, tx: &mut Tx) {
    s.ws_menu = false;
    s.open_status_modal(tx);
}

fn clear_status(s: &mut State, _: &mut Tx) {
    s.ws_menu = false;
    s.command(Command::Availability(Availability::ClearStatus));
}

fn toggle_away(s: &mut State, _: &mut Tx) {
    s.ws_menu = false;
    let away = !s.view_state().self_away;
    s.command(Command::Availability(Availability::SetPresence { away }));
}

/// Your dot and "Active" or "Away", as others see you.
fn presence_line(presence: Presence, t: &Theme) -> El {
    let dot = avatar::Dot {
        place: avatar::Place::Pane,
        size: PRESENCE_DOT_LARGE,
        ring: 0.0,
        ring_color: t.popup_bg,
        away_ink: t.text_secondary,
    };
    row()
        .key("workspace-menu-presence")
        .gap(z(6.0))
        .center_y()
        .child(avatar::dot("workspace-menu", presence, dot, t))
        .child(
            text(avatar::presence_word(presence))
                .font(TextStyle::new(SIDEBAR_FONT - z(1.0), 400.0))
                .color(t.text_secondary),
        )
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
                    // No hover text: the row says it.
                    .map(|e| {
                        let key = "workspace-menu-status-emoji".into();
                        profile::status_chip(s, e, "", 16.0, key, t)
                    }),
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

fn resume(s: &mut State, _: &mut Tx) {
    s.ws_menu = false;
    s.command(Command::EndSnooze);
}

fn pause(s: &mut State, _: &mut Tx) {
    s.ws_menu = false;
    s.open_pause_menu();
}

impl State {
    /// The Pause notifications rows (D11), where the workspace menu was; Custom opens the date
    /// and time modal.
    fn open_pause_menu(&mut self) {
        let v = self.view_state();
        let mut items = vec![Item::header("Pause notifications")];
        for (i, o) in v.dnd_menu.options.iter().enumerate() {
            let item = Item::new(format!("pause-{i}"), o.label.clone());
            items.push(match o.kind {
                Some(pause) => {
                    item.on(move |s: &mut State, _: &mut Tx| s.command(Command::Snooze { pause }))
                }
                None => item.on(|s: &mut State, _: &mut Tx| s.open_pause_modal()),
            });
        }
        items.push(Item::separator());
        items.push(
            Item::new("pause-schedule", "Set a notification schedule").on(
                |s: &mut State, _: &mut Tx| {
                    s.open_prefs_at_schedule();
                },
            ),
        );
        let anchor = Anchor::Element {
            key: tile_key(&v.team_id),
            placement: Placement::RightStart,
            gap: MENU_GAP,
        };
        self.open_menu(Menu::new("pause-menu", anchor, items).width(PAUSE_MENU_W));
    }
}

/// "Pause notifications"; while paused the paused-until line and "Resume notifications".
fn pause_items(
    s: &State,
    item: &impl Fn(&str, String, Color, Option<fn(&mut State, &mut Tx)>) -> El,
    t: &Theme,
) -> Vec<El> {
    let dnd = &s.view_state().dnd_menu;
    let Some(until) = &dnd.paused_until_label else {
        return vec![item(
            "workspace-menu-pause",
            "Pause notifications".into(),
            t.text_strong,
            Some(pause),
        )];
    };
    vec![
        row()
            .key("workspace-menu-paused")
            .w_full()
            .h(MENU_ITEM_H)
            .px(MENU_ITEM_PAD_X)
            .center_y()
            .child(
                text(until.clone())
                    .font(TextStyle::new(SIDEBAR_FONT - z(1.0), 400.0))
                    .color(t.text_secondary),
            ),
        item(
            "workspace-menu-resume",
            "Resume notifications".into(),
            t.text_strong,
            Some(resume),
        ),
    ]
}

fn preferences(s: &mut State, tx: &mut Tx) {
    s.ws_menu = false;
    s.open_prefs_from_menu(tx);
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
                )
                .children(v.self_presence.map(|p| presence_line(p, t))),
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
    let away = if v.self_away {
        "Set yourself as active"
    } else {
        "Set yourself as away"
    };
    surface = surface.child(item(
        "workspace-menu-away",
        away.into(),
        t.text_strong,
        Some(toggle_away),
    ));
    surface = surface.children(pause_items(s, &item, t));
    surface = surface
        .child(item(
            "workspace-menu-prefs",
            "Preferences...".into(),
            t.text_strong,
            Some(preferences),
        ))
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
