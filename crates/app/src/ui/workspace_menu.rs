//! The rail's two menus, one surface and one set of items. The workspace menu sits beside the
//! active tile: name and address, Preferences, "Keyboard shortcuts", "Sign out of <name>". The profile menu sits beside
//! your avatar: your status, presence and pause, your profile, Preferences and sign-out. Both
//! start with "Sign in again" while Slack has ended the session. They appear at once and fade out
//! over `Motion::SHORT`.

use super::{
    State, avatar, bounds,
    clickable::clickable,
    menu::{self, Anchor, Item, Menu},
    profile,
    rail::{SELF_KEY, tile_key},
    switcher::appear_now,
    theme::*,
};
use rune::{Color, El, TextStyle, Tx, col, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{Availability, Command, Presence};

/// The pause menu's width.
const PAUSE_MENU_W: f32 = 220.0;

/// Which of the rail's menus is open.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum WhichMenu {
    Workspace,
    Profile,
}

pub(super) type Press = fn(&mut State, &mut Tx);

fn close(s: &mut State) {
    s.rail_menu = None;
}

fn set_status(s: &mut State, tx: &mut Tx) {
    close(s);
    s.open_status_modal(tx);
}

fn clear_status(s: &mut State, _: &mut Tx) {
    close(s);
    s.command(Command::Availability(Availability::ClearStatus));
}

fn toggle_away(s: &mut State, _: &mut Tx) {
    close(s);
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
        .key("profile-menu-presence")
        .gap(z(6.0))
        .center_y()
        .child(avatar::dot("profile-menu", presence, dot, t))
        .child(
            text(avatar::presence_word(presence))
                .font(TextStyle::new(SIDEBAR_FONT - z(1.0), 400.0))
                .color(t.text_secondary),
        )
}

/// A one-line label that gives way to the menu's width.
fn label(label: String, font: TextStyle, color: Color) -> El {
    text(label)
        .font(font)
        .color(color)
        .truncate()
        .min_w(0.0)
        .shrink()
}

/// A row of either menu, pressed by a click, Space or Return.
pub(super) fn pressable(row: El, action: Option<Press>, t: &Theme) -> El {
    clickable(row.press_on_return(), t.hover_pane, action)
}

/// A row of either menu, without its content.
pub(super) fn menu_row(key: &str) -> El {
    row()
        .key(key.to_string())
        .w_full()
        .h(MENU_ITEM_H)
        .px(MENU_ITEM_PAD_X)
        .center_y()
}

fn item(key: &str, words: String, color: Color, action: Option<Press>, t: &Theme) -> El {
    let font = TextStyle::new(SIDEBAR_FONT, 400.0);
    let row = menu_row(key)
        .role("menuitem")
        .radius(MENU_ITEM_RADIUS)
        .child(label(words, font, color));
    pressable(row, action, t)
}

/// "Sign in again", while Slack has ended the session.
fn sign_in_item(s: &State, key: &str, t: &Theme) -> Option<El> {
    s.view_state().status.session_ended().then(|| {
        let add = s.can_add_workspace().then_some(sign_in_again as Press);
        item(key, "Sign in again".into(), t.text_strong, add, t)
    })
}

/// "Preferences…" and "Sign out of <workspace>", in both menus.
fn prefs_item(key: &str, t: &Theme) -> El {
    let words = "Preferences…".into();
    item(key, words, t.text_strong, Some(preferences), t)
}

fn sign_out_item(s: &State, key: &str, t: &Theme) -> El {
    let words = format!("Sign out of {}", s.view_state().workspace_name);
    item(key, words, t.danger, Some(State::ask_sign_out), t)
}

/// "Update your status"; with one set, the status (opens the modal) and "Clear status".
fn status_items(s: &State, t: &Theme) -> Vec<El> {
    let key = "profile-menu-status";
    let Some(st) = &s.view_state().self_status else {
        let words = "Update your status".into();
        return vec![item(key, words, t.text_strong, Some(set_status), t)];
    };
    let current = menu_row(key)
        .role("menuitem")
        .gap(z(6.0))
        .radius(MENU_ITEM_RADIUS)
        .children(
            st.emoji
                .as_ref()
                // No hover text: the row says it.
                .map(|e| {
                    let key = "profile-menu-status-emoji".into();
                    profile::status_chip(s, e, "", 16.0, key, t)
                }),
        )
        .child(label(
            st.label.clone(),
            TextStyle::new(SIDEBAR_FONT, 400.0),
            t.text_strong,
        ));
    vec![
        pressable(current, Some(set_status), t),
        item(
            "profile-menu-clear-status",
            "Clear status".into(),
            t.text_strong,
            Some(clear_status),
            t,
        ),
    ]
}

fn resume(s: &mut State, _: &mut Tx) {
    close(s);
    s.command(Command::EndSnooze);
}

fn pause(s: &mut State, _: &mut Tx) {
    close(s);
    s.open_pause_menu();
}

impl State {
    /// The Pause notifications rows (D11), where the profile menu was; Custom opens the date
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
            key: SELF_KEY.into(),
            placement: Placement::RightEnd,
            gap: MENU_GAP,
        };
        self.open_menu(Menu::new("pause-menu", anchor, items).width(PAUSE_MENU_W));
    }

    /// A press on your avatar: opens the profile menu, a second one closes it.
    pub(super) fn toggle_profile_menu(&mut self) {
        if self.rail_menu == Some(WhichMenu::Profile) {
            self.rail_menu = None;
        } else {
            self.open.msg_focus = None;
            self.rail_menu = Some(WhichMenu::Profile);
        }
    }
}

/// "Pause notifications"; while paused the paused-until line and "Resume notifications".
fn pause_items(s: &State, t: &Theme) -> Vec<El> {
    let dnd = &s.view_state().dnd_menu;
    let Some(until) = &dnd.paused_until_label else {
        let words = "Pause notifications".into();
        let key = "profile-menu-pause";
        return vec![item(key, words, t.text_strong, Some(pause), t)];
    };
    let font = TextStyle::new(SIDEBAR_FONT - z(1.0), 400.0);
    vec![
        menu_row("profile-menu-paused").child(label(until.clone(), font, t.text_secondary)),
        item(
            "profile-menu-resume",
            "Resume notifications".into(),
            t.text_strong,
            Some(resume),
            t,
        ),
    ]
}

fn preferences(s: &mut State, tx: &mut Tx) {
    close(s);
    s.open_prefs_from_menu(tx);
}

fn sign_in_again(s: &mut State, _: &mut Tx) {
    close(s);
    s.add_workspace();
}

/// Your own full profile.
fn own_profile(s: &mut State, tx: &mut Tx) {
    close(s);
    if let Some(id) = s.view_state().self_id.clone() {
        s.open_full_profile(&id, tx);
    }
}

/// The block over a menu's items: a bold line, then what `under` adds.
fn header(key: &str, name: &str, under: Option<El>, t: &Theme) -> El {
    let font = TextStyle::new(SIDEBAR_FONT, 700.0);
    col()
        .key(key.to_string())
        .w_full()
        .px(MENU_ITEM_PAD_X)
        .py(z(6.0))
        .children((!name.is_empty()).then(|| label(name.to_string(), font, t.text_strong).w_full()))
        .children(under)
}

fn move_up(s: &mut State, _: &mut Tx) {
    move_by(s, true);
}

fn move_down(s: &mut State, _: &mut Tx) {
    move_by(s, false);
}

fn move_by(s: &mut State, up: bool) {
    close(s);
    if let Some((team, anchor, side)) = s.workspace_step(up) {
        s.move_workspace(&team, &anchor, side);
    }
}

/// "Move workspace up" and "down", with more than one; disabled at that end.
fn move_items(s: &State, t: &Theme) -> Vec<El> {
    if s.workspace_count() < 2 {
        return Vec::new();
    }
    let step = |key, words: &str, up, press: Press| {
        let action = s.workspace_step(up).map(|_| press);
        item(key, words.into(), t.text_strong, action, t)
    };
    vec![
        step("workspace-menu-move-up", "Move workspace up", true, move_up),
        step(
            "workspace-menu-move-down",
            "Move workspace down",
            false,
            move_down,
        ),
    ]
}

fn workspace_rows(s: &State, t: &Theme) -> Vec<El> {
    let v = s.view_state();
    let small = TextStyle::new(SIDEBAR_FONT - z(1.0), 400.0);
    let url = label(v.workspace_url.clone(), small, t.text_secondary).w_full();
    let head = header("workspace-menu-header", &v.workspace_name, Some(url), t);
    let mut rows = vec![head];
    rows.extend(sign_in_item(s, "workspace-menu-signin", t));
    rows.push(prefs_item("workspace-menu-prefs", t));
    rows.push(super::shortcuts::menu_item(t));
    rows.extend(move_items(s, t));
    rows.push(sign_out_item(s, "workspace-menu-signout", t));
    rows
}

fn profile_rows(s: &State, t: &Theme) -> Vec<El> {
    let v = s.view_state();
    let presence = v.self_presence.map(|p| presence_line(p, t));
    let head = header("profile-menu-header", &v.self_name, presence, t);
    let mut rows = vec![head];
    rows.extend(sign_in_item(s, "profile-menu-signin", t));
    rows.extend(status_items(s, t));
    let away = if v.self_away {
        "Set yourself as active"
    } else {
        "Set yourself as away"
    };
    rows.push(item(
        "profile-menu-away",
        away.into(),
        t.text_strong,
        Some(toggle_away),
        t,
    ));
    rows.extend(pause_items(s, t));
    rows.push(menu::separator(t).key("profile-menu-separator-1"));
    let open = v.self_id.is_some().then_some(own_profile as Press);
    let words = "Profile".into();
    rows.push(item("profile-menu-profile", words, t.text_strong, open, t));
    rows.push(prefs_item("profile-menu-prefs", t));
    rows.push(menu::separator(t).key("profile-menu-separator-2"));
    rows.push(sign_out_item(s, "profile-menu-signout", t));
    rows
}

/// The rail menu that is open, the workspace's or your own.
pub(super) fn popover(s: &State, t: &Theme) -> Option<El> {
    let (key, rows, anchor, placement) = match s.rail_menu? {
        WhichMenu::Workspace => (
            "workspace-menu",
            workspace_rows(s, t),
            tile_key(&s.view_state().team_id),
            Placement::RightStart,
        ),
        WhichMenu::Profile => (
            "profile-menu",
            profile_rows(s, t),
            SELF_KEY.to_string(),
            Placement::RightEnd,
        ),
    };
    let list = col().key(format!("{key}-list")).w_full().children(rows);
    let surface = bounds::surface(menu::surface(key, t))
        .min_w(WORKSPACE_MENU_MIN_W)
        .max_w(RAIL_MENU_MAX_W)
        // It scrolls in a window too short for it.
        .child(bounds::scrolling(list))
        // Esc and a press outside close it.
        .modal(true, close);
    let placed = FloatingPlacement::new(placement)
        .gap(MENU_GAP)
        .apply(surface, &anchor);
    Some(appear_now(placed))
}
