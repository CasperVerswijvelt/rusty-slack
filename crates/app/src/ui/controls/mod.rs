//! The controls of an app message, drawn from [`slack_core::interact::control::Control`]:
//! buttons, the overflow menu, selects, pickers, checkboxes and radios. A single select with its
//! own options opens the shared menu, one that searches or takes several picks the popover, a
//! picker its own. A button of an app's ephemeral message goes its own way
//! ([`ControlRow::press`]). Every other control draws disabled with a tooltip and sends nothing.

mod choices;
mod confirm;
mod menu;
mod picker;
mod popover;

pub(super) use choices::group as choice_group;
pub(super) use confirm::{PendingUse, view as confirm_view};
pub(super) use picker::{Pickers, view as picker_view};
pub(super) use popover::{Popover, view as popover_view};

use super::{
    State,
    blocks::Owner,
    clickable::{DISABLED, clickable, waiting},
    icons,
    modal::SMALL,
    theme::*,
    tooltip::tip,
};
use rune::{Color, El, TextStyle, Tx, icon, row, text};
use slack_core::interact::Choice;
use slack_core::interact::control::{Control, Kind};
use slack_core::{Command, ControlPress, ControlRow, ControlStyle};

/// The tooltip of a control that does nothing yet.
const NOT_YET: &str = "Not supported yet. Open in Slack to use it.";

/// The key of the overflow or select menu of an app message.
pub(super) const BLOCK_MENU: &str = "block-menu";

/// The message a control is in; `None` for one of a dialog.
type PendingOwner = Option<(super::Pane, String)>;

/// How a control is drawn and used.
#[derive(Clone, Copy, PartialEq)]
enum Drawn {
    Button,
    /// A single select with its own options.
    Select,
    Overflow,
    /// A select that searches or takes several picks.
    Popover,
    /// A date, a time, or both.
    Picker,
    /// Checkboxes or radios.
    Choices,
    /// Not usable here: a disabled button.
    Unsupported,
}

fn drawn(c: &ControlRow) -> Drawn {
    match c.control.kind {
        // An ephemeral message's button has no control of its own that can be used.
        _ if c.press.is_some() => Drawn::Button,
        Kind::Button => Drawn::Button,
        Kind::Menu {
            multi: false,
            search: None,
            ..
        } => Drawn::Select,
        Kind::Menu { .. } => Drawn::Popover,
        Kind::Overflow => Drawn::Overflow,
        Kind::Date | Kind::Time | Kind::DateTime => Drawn::Picker,
        Kind::Checkboxes | Kind::Radios => Drawn::Choices,
        Kind::Unsupported => Drawn::Unsupported,
    }
}

/// Opens the link of an app's button or option: the one place one is opened.
fn open_app_link(url: &str, tx: &mut Tx) {
    let _ = tx.open_url(url);
}

/// One control of message `owner`, `None` for one of a dialog. A link opens through the opener,
/// a use goes to the app; the rest are dimmed. A control that waits for its app is dimmed too,
/// without the tooltip.
pub(super) fn control(
    s: &State,
    c: &ControlRow,
    key: String,
    owner: Option<Owner>,
    t: &Theme,
) -> El {
    let ctl = &c.control;
    let drawn = drawn(c);
    let owner: PendingOwner = owner.map(|o| (o.pane, o.ts.to_string()));
    if drawn == Drawn::Choices {
        return choices::group(s, ctl, key, owner, true, t);
    }
    let (b, hover) = look(ctl, drawn, key.clone(), t);
    if ctl.busy && drawn != Drawn::Unsupported {
        return waiting(b).opacity(CONTROL_DISABLED_OPACITY);
    }
    if !ctl.enabled {
        let b = clickable(b, hover, DISABLED).opacity(CONTROL_DISABLED_OPACITY);
        return if c.press.is_some() || ctl.busy {
            b
        } else {
            tip(b, NOT_YET, "")
        };
    }
    if let Some(ControlPress { id, rev, button }) = c.press {
        return clickable(
            b,
            hover,
            Some(move |s: &mut State| s.command(Command::PressEphemeral { id, rev, button })),
        )
        .press_on_return();
    }
    if drawn == Drawn::Button {
        if let Some(link) = ctl.link.clone() {
            return clickable(
                b,
                hover,
                Some(move |_: &mut State, tx: &mut Tx| open_app_link(&link, tx)),
            )
            .press_on_return();
        }
        let ctl = ctl.clone();
        return clickable(
            b,
            hover,
            Some(move |s: &mut State| {
                s.use_control(owner.clone(), &key, &ctl, Choice::Press);
            }),
        )
        .press_on_return();
    }
    let ctl = ctl.clone();
    if drawn == Drawn::Picker {
        return clickable(
            b,
            hover,
            Some(move |s: &mut State, tx: &mut Tx| {
                s.open_app_picker(owner.clone(), &key, &ctl, tx);
            }),
        )
        .press_on_return();
    }
    if drawn == Drawn::Popover {
        return clickable(
            b,
            hover,
            Some(move |s: &mut State, tx: &mut Tx| {
                s.open_control_popover(owner.clone(), &key, &ctl, tx);
            }),
        )
        .press_on_return();
    }
    clickable(
        b,
        hover,
        Some(move |s: &mut State, tx: &mut Tx| {
            let owner = owner.as_ref().map(|(pane, ts)| (*pane, ts.as_str()));
            s.open_control_menu(owner, &key, &ctl, tx.press_point().is_none());
        }),
    )
    .press_on_return()
}

/// The element of `c` without what a press does, and its hover fill.
fn look(c: &Control, drawn: Drawn, key: String, t: &Theme) -> (El, Color) {
    let (style, label) = (c.style, c.shown());
    let (fill, color, hover) = match style {
        ControlStyle::Default => (t.pane_bg, t.text_strong, t.hover_pane),
        ControlStyle::Primary => (t.primary_bg, Color::WHITE, t.hover_send),
        ControlStyle::Danger => (t.danger, Color::WHITE, t.hover_send),
    };
    let base = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .radius(SMALL.radius);
    let words = |weight: f32, color: Color| {
        text(label.clone())
            .font(TextStyle::new(SMALL.font, weight).lh(SMALL.font * 1.3))
            .color(color)
            .truncate()
            .help_when_truncated(label.clone())
            .min_w(0.0)
            .shrink()
    };
    let select = matches!(drawn, Drawn::Select | Drawn::Popover | Drawn::Picker);
    let b = if drawn == Drawn::Overflow {
        base.size(SMALL.h, SMALL.h)
            .fill(t.pane_bg)
            .border(CONTROL_BORDER, t.composer_border)
            .center()
            .child(icon(&icons::MORE, CONTROL_MORE_GLYPH).color(t.text_secondary))
    } else if select {
        base.min_h(SMALL.h)
            .max_w(CONTROL_MAX_W)
            .min_w(0.0)
            .px(SMALL.pad_x)
            .py(CONTROL_PAD_Y)
            .fill(t.pane_bg)
            .border(CONTROL_BORDER, t.composer_border)
            .center_y()
            .gap(CONTROL_GAP)
            .shrink()
            .child(words(400.0, t.text_strong))
            .child(icon(&icons::CHEVRON_DOWN, CONTROL_CHEVRON).color(t.text_secondary))
    } else {
        let b = base
            .min_h(SMALL.h)
            .min_w(SMALL.min_w)
            .max_w(CONTROL_MAX_W)
            .px(SMALL.pad_x)
            .py(CONTROL_PAD_Y)
            .fill(fill)
            .center()
            .shrink()
            .child(words(700.0, color));
        if style == ControlStyle::Default {
            b.border(CONTROL_BORDER, t.composer_border)
        } else {
            b
        }
    };
    // The overflow's hover is its plain one whatever its style.
    let hover = if drawn == Drawn::Overflow || select {
        t.hover_pane
    } else {
        hover
    };
    (b, hover)
}

impl State {
    /// Sends `choice` of `control`, after its confirm when it has one. The choice it has already
    /// asks and sends nothing. `anchor` is the key of the control's element.
    pub(super) fn use_control(
        &mut self,
        owner: PendingOwner,
        anchor: &str,
        control: &Control,
        choice: Choice,
    ) {
        let (Some(id), Some(stamp)) = (control.id.clone(), control.stamp) else {
            return;
        };
        if !control.sends(&choice) {
            return;
        }
        let command = Command::UseControl { id, stamp, choice };
        match &control.confirm {
            Some(c) => {
                self.confirm_use = Some(PendingUse {
                    owner,
                    anchor: anchor.to_string(),
                    stamp: Some(stamp),
                    confirm: c.clone(),
                    command,
                    cancel: None,
                });
            }
            None => self.command(command),
        }
    }
}

/// Closes core's menu, sending its picks or not.
fn close_menu(send: bool, confirmed: bool) -> Command {
    Command::CloseControlMenu { send, confirmed }
}

impl State {
    /// Opens what a dialog's menu or picker box opens, as the same control of a message does.
    pub(super) fn open_dialog_choice(&mut self, anchor: &str, c: &Control, tx: &mut Tx) {
        match c.kind {
            Kind::Menu {
                multi: false,
                search: None,
                ..
            } => self.open_control_menu(None, anchor, c, tx.press_point().is_none()),
            Kind::Menu { .. } => self.open_control_popover(None, anchor, c, tx),
            Kind::Date | Kind::Time | Kind::DateTime => self.open_app_picker(None, anchor, c, tx),
            _ => {}
        }
    }

    /// Every popover, picker, menu and confirm of an app's control goes, not closed by the user:
    /// nothing is sent and core's menu closes too.
    pub(super) fn drop_app_popups(&mut self) {
        self.drop_control_popover();
        self.app_picker.open = None;
        self.drop_app_confirm();
        self.menu.take_if(|m| m.is_block_menu());
    }

    pub(super) fn drop_control_popover(&mut self) {
        if self.control_popover.take().is_some() {
            self.command(close_menu(false, false));
        }
    }

    /// Also the confirm's Cancel.
    pub(super) fn drop_app_confirm(&mut self) {
        if let Some(c) = self.confirm_use.take().and_then(|p| p.cancel) {
            self.command(c);
        }
    }
}
