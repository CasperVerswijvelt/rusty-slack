//! Navigation history in the title bar: back and forward arrows and a clock that opens the
//! "Recent" list of conversations. What history holds and skips is `slack_core::History`; the
//! list is `slack_core::recent_items`. Mouse buttons 4 and 5 and Cmd+[ / Cmd+] (Alt+Left/Right
//! off macOS) step too.

use super::{
    State,
    clickable::clickable,
    icons,
    quick_switcher::{GLYPH, item_glyph},
    switcher::appear_now,
    theme::*,
};
use rune::{El, Icon, PointerButton, ScrollSpec, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::{Command, JumpItem, RECENT_LIMIT, recent_items};

/// Key of the clock button: the list hangs under it.
const RECENT_KEY: &str = "nav-recent";
const RECENT_PAD: f32 = z(12.0);
const RECENT_FONT: f32 = z(14.0);
/// Space kept between the list and the window's bottom edge.
const RECENT_WINDOW_GAP: f32 = z(40.0);

impl State {
    /// Back or forward one place. Does nothing when there is none.
    pub(super) fn nav_step(&mut self, forward: bool) {
        let can = if forward {
            self.view.can_forward
        } else {
            self.view.can_back
        };
        if can {
            self.recent_open = false;
            self.command(if forward {
                Command::Forward
            } else {
                Command::Back
            });
        }
    }

    /// The history keys: Cmd+[ and Cmd+] on macOS, Alt+Left and Alt+Right elsewhere.
    pub(super) fn nav_key(&mut self, ev: &rune::KeyEvent) -> bool {
        let m = ev.mods;
        let alt_arrow = cfg!(not(target_os = "macos"))
            && m.alt
            && !m.cmd
            && !m.ctrl
            && !m.shift
            && matches!(ev.key, rune::Key::Left | rune::Key::Right);
        if alt_arrow {
            self.nav_step(ev.key == rune::Key::Right);
            return true;
        }
        if m.cmd && !m.alt && !m.ctrl && !m.shift && (ev.is_command('[') || ev.is_command(']')) {
            self.nav_step(ev.is_command(']'));
            return true;
        }
        false
    }

    /// The mouse's back and forward buttons, seen anywhere in the window.
    fn nav_button(&mut self, b: PointerButton) {
        if self.modal_open() {
            return;
        }
        match b {
            PointerButton::Back => self.nav_step(false),
            PointerButton::Forward => self.nav_step(true),
            _ => {}
        }
    }

    /// The conversations of the Recent list, newest first.
    fn recent_list(&self) -> Vec<JumpItem> {
        recent_items(&self.view.jump_items(), &self.view.recents, RECENT_LIMIT)
    }

    fn open_recent(&mut self) {
        self.msg_focus = None;
        self.recent_open = true;
    }

    fn recent_pick(&mut self, id: String) {
        self.recent_open = false;
        self.command(Command::OpenChannel(id));
    }
}

fn nav_button(
    key: &'static str,
    label: &'static str,
    glyph: &'static Icon,
    t: &Theme,
    press: Option<fn(&mut State)>,
) -> El {
    clickable(
        row()
            .key(key)
            .role("button")
            .label(label)
            .help(label)
            .size(NAV_BTN, NAV_BTN)
            .radius(TOOLBAR_BUTTON_RADIUS)
            .center()
            .child(icon(glyph, NAV_GLYPH).color(t.title_search_text)),
        t.hover_rail,
        press,
    )
}

/// The three buttons. Arrows are disabled with nothing to go to; the clock with no recents.
pub(super) fn buttons(s: &State, t: &Theme) -> El {
    let v = &s.view;
    let back = v
        .can_back
        .then_some((|s: &mut State| s.nav_step(false)) as fn(&mut State));
    let fwd = v
        .can_forward
        .then_some((|s: &mut State| s.nav_step(true)) as fn(&mut State));
    let recent = (!s.recent_list().is_empty()).then_some(State::open_recent as fn(&mut State));
    row()
        .key("nav-buttons")
        .h_full()
        .gap(z(2.0))
        .center_y()
        .child(nav_button("nav-back", "Back", &icons::ARROW_LEFT, t, back))
        .child(nav_button(
            "nav-forward",
            "Forward",
            &icons::ARROW_RIGHT,
            t,
            fwd,
        ))
        .child(nav_button(RECENT_KEY, "Recent", &icons::CLOCK, t, recent))
        // Window-wide: the mouse's back and forward buttons work wherever the pointer is.
        .on_any_press(|s: &mut State, b: PointerButton, _, _: &mut Tx| s.nav_button(b))
}

/// The "Recent" list under the clock, while open.
pub(super) fn popover(s: &State, t: &Theme, window_h: f32) -> Option<El> {
    if !s.recent_open {
        return None;
    }
    let items = s.recent_list();
    let rows = items.into_iter().map(|i| recent_row(s, t, i));
    let list = col()
        .key("nav-recent-list")
        .w_full()
        .max_h((window_h - TITLE_BAR_H - RECENT_WINDOW_GAP).max(RECENT_ROW_H))
        .scroll(ScrollSpec::default())
        .children(rows);
    let surface = col()
        .key("nav-recent-menu")
        .role("menu")
        .label("Recent")
        .w(RECENT_W)
        .padding(MENU_PAD)
        .radius(MENU_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .child(
            row()
                .w_full()
                .h(RECENT_ROW_H)
                .px(RECENT_PAD)
                .center_y()
                .child(
                    text("Recent")
                        .font(TextStyle::new(RECENT_FONT - z(2.0), 400.0))
                        .color(t.text_tertiary),
                ),
        )
        .child(list)
        // Esc and a press outside close it.
        .modal(true, |s: &mut State| s.recent_open = false);
    let placed = FloatingPlacement::new(Placement::BottomStart)
        .gap(MENU_GAP)
        .apply(surface, RECENT_KEY);
    Some(appear_now(placed))
}

fn recent_row(s: &State, t: &Theme, item: JumpItem) -> El {
    let id = item.id.clone();
    let glyph = item_glyph(s, t, &item, t.text_secondary, t.popup_bg);
    clickable(
        row()
            .key(format!("nav-recent-{}", item.id))
            .role("menuitem")
            .label(item.label.clone())
            .w_full()
            .h(RECENT_ROW_H)
            .px(RECENT_PAD)
            .gap(RECENT_PAD - z(2.0))
            .radius(MENU_ITEM_RADIUS)
            .center_y()
            .child(row().w(GLYPH).center().child(glyph))
            .child(
                text(item.label)
                    .font(TextStyle::new(RECENT_FONT, 400.0))
                    .color(t.text_strong)
                    .truncate(),
            ),
        t.hover_pane,
        Some(move |s: &mut State| s.recent_pick(id.clone())),
    )
}

/// A spacer of `w` that drags the window, like the rest of the title bar.
pub(super) fn drag(key: &'static str, w: f32) -> El {
    el().key(key).w(w).h_full().window_drag()
}
