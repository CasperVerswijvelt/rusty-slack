//! Preferences > Notifications, "Exceptions to the defaults": each conversation with its own
//! level or a mute, three toggles as the bell menu's rows, and "Reset to default". Core owns the
//! list and what each press sends (`ExceptionRow`).

use super::{FONT, heading, notifications::LEVELS, picked};
use crate::ui::{State, avatar, clickable::clickable, icons, switcher::listed, theme::*, tooltip};
use rune::{Color, Cursor, El, Icon, TextStyle, Tx, col, icon, row, text};
use slack_core::{BellChoice, ChannelKind, Command, ExceptionRow};

const ROW_H: f32 = 44.0;
const BUTTON: f32 = 28.0;
const GLYPH: f32 = 20.0;
const NO_RESET: &str =
    "Your default is Nothing, which one conversation cannot be set to. Mute it instead.";
const EMPTY: &str = "No exceptions. Every conversation follows the defaults.";

/// What a press in a row asks for.
#[derive(Clone, Copy)]
enum Press {
    Choose(BellChoice),
    Reset,
}

impl Press {
    /// Starts the button's key.
    fn part(self) -> &'static str {
        match self {
            Press::Choose(BellChoice::AllNewPosts) => "exc-all",
            Press::Choose(BellChoice::JustMentions) => "exc-mentions",
            Press::Choose(BellChoice::MuteAndHide) => "exc-mute",
            Press::Reset => "exc-reset",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Press::Choose(c) => c.label(),
            Press::Reset => "Reset to default",
        }
    }

    fn glyph(self) -> (&'static Icon, f32) {
        match self {
            Press::Choose(BellChoice::AllNewPosts) => (&icons::MEGAPHONE_16, 16.0),
            Press::Choose(BellChoice::JustMentions) => (&icons::MENTION_16, 16.0),
            Press::Choose(BellChoice::MuteAndHide) => (&icons::BELL_OFF_14, 14.0),
            Press::Reset => (&icons::CLOSE_14, 14.0),
        }
    }
}

impl State {
    fn exception_press(&mut self, id: &str, press: Press, tx: &mut Tx) {
        let rows = &self.view_state().notify_pane.exceptions;
        let Some(at) = rows.iter().position(|r| r.id == id) else {
            return;
        };
        let (commands, goes): (Vec<Command>, bool) = match press {
            Press::Choose(c) => (rows[at].choose(c), rows[at].leaves_on(c)),
            Press::Reset => (rows[at].reset(), true),
        };
        // From the keyboard the focus goes on: the next row's same button, else the previous
        // one's, else the checked default above.
        if goes && tx.focus_visible() {
            // A disabled Reset takes no focus.
            let takes = |r: &&ExceptionRow| !matches!(press, Press::Reset) || r.can_reset();
            let near = rows[at + 1..].iter().find(takes);
            let near = near.or_else(|| rows[..at].iter().rev().find(takes));
            let key = match near {
                Some(r) => Some(format!("{}-{}", press.part(), r.id)),
                None => {
                    let global = self.view_state().notify_pane.global;
                    let checked = LEVELS.iter().find(|(level, _)| *level == global);
                    checked.map(|(_, key)| key.to_string())
                }
            };
            if let Some(key) = key {
                tx.focus(key, true);
            }
        }
        for command in commands {
            self.command(command);
        }
    }
}

pub(super) fn view(s: &State, t: &Theme) -> El {
    let exceptions = &s.view_state().notify_pane.exceptions;
    let rows = exceptions.iter().map(|r| line(s, r, t)).collect();
    col()
        .w_full()
        .gap(8.0)
        .child(heading(t, "Exceptions to the defaults"))
        .children(picked::list("exc", rows, EMPTY, t))
}

fn line(s: &State, r: &ExceptionRow, t: &Theme) -> El {
    let glyph = match r.kind {
        ChannelKind::Channel => text("#")
            .font(TextStyle::new(FONT + 1.0, 400.0))
            .color(t.text_secondary),
        ChannelKind::PrivateChannel => icon(&icons::LOCK_14, 14.0).color(t.text_secondary),
        ChannelKind::Im | ChannelKind::Mpim => avatar::tile(
            s,
            r.avatar.as_ref(),
            r.tile.clone(),
            GLYPH,
            4.0,
            SECONDARY_FONT,
            (t.badge_text, t.badge_bg),
        ),
    };
    let until = r.bell.temp_muted_until_label.as_ref().map(|label| {
        text(label.clone())
            .font(TextStyle::new(FONT - 2.0, 400.0))
            .color(t.text_tertiary)
            .truncate()
    });
    let name = col()
        .min_w(0.0)
        .grow(1.0)
        .shrink()
        .child(picked::name(&r.name, t))
        .children(until);
    let choice = r.bell.choice();
    let toggles = row()
        .role("group")
        .label(format!("Notifications for {}", r.name))
        .gap(2.0)
        .children(BellChoice::ALL.map(|c| button(r, Press::Choose(c), Some(c == choice), t)));
    let line = row()
        .key(format!("exc-row-{}", r.id))
        .w_full()
        .min_h(ROW_H)
        .px(8.0)
        .gap(10.0)
        .center_y()
        .child(row().w(GLYPH).center().a11y_hidden().child(glyph))
        .child(name)
        .child(toggles)
        .child(button(r, Press::Reset, None, t));
    listed(format!("exc-item-{}", r.id), col().w_full().child(line))
}

/// An icon button of a row; `pressed` makes it a toggle.
fn button(r: &ExceptionRow, press: Press, pressed: Option<bool>, t: &Theme) -> El {
    let on = pressed == Some(true);
    let ink = if on { Color::WHITE } else { t.toolbar_glyph };
    let (glyph, size) = press.glyph();
    let mut b = row()
        .key(format!("{}-{}", press.part(), r.id))
        .role("button")
        .label(format!("{}, {}", press.label(), r.name))
        .size(BUTTON, BUTTON)
        .radius(6.0)
        .center()
        .child(icon(glyph, size).color(ink));
    if let Some(on) = pressed {
        b = b.checked(on);
    }
    if on {
        b = b.fill(t.accent_blue);
    }
    let id = r.id.clone();
    let action = move |s: &mut State, tx: &mut Tx| s.exception_press(&id, press, tx);
    let blocked = matches!(press, Press::Reset) && !r.can_reset();
    if blocked {
        b = b.description(NO_RESET);
    }
    // The pressed toggle does nothing, so it gets no hover and no pointer.
    let hover = if on { Color::TRANSPARENT } else { t.hover_pane };
    let mut b = clickable(b, hover, (!blocked).then_some(action)).press_on_return();
    if on {
        b = b.cursor(Cursor::Default);
    }
    tooltip::tip(
        b,
        if blocked { NO_RESET } else { press.label() },
        Vec::new(),
    )
}
