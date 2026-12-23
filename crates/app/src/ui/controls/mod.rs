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
    clickable::{DISABLED, clickable},
    icons,
    modal::SMALL,
    theme::*,
    tooltip::tip,
};
use rune::{Color, El, TextStyle, Tx, icon, row, text};
use slack_core::interact::Choice;
use slack_core::interact::control::{Control, Kind};
use slack_core::{Command, ControlKind, ControlPress, ControlRow, ControlStyle};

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
    /// Not usable here. It keeps the look of [`ControlRow::kind`].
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

/// Whether a press of `c` opens a menu.
pub(super) fn opens_menu(c: &ControlRow) -> bool {
    matches!(drawn(c), Drawn::Select | Drawn::Overflow)
}

/// One control. A link opens through the opener, a use goes to the app; the
/// rest are dimmed. A control that waits for its app is dimmed too, without the tooltip.
pub(super) fn control(s: &State, c: &ControlRow, key: String, owner: Owner, t: &Theme) -> El {
    let ctl = &c.control;
    let drawn = drawn(c);
    if drawn == Drawn::Choices {
        let owner = Some((owner.pane, owner.ts.to_string()));
        return choices::group(s, ctl, key, owner, t);
    }
    let live = match drawn {
        _ if c.press.is_some() => c.enabled(),
        Drawn::Unsupported => false,
        Drawn::Select => ctl.enabled && ctl.groups.iter().any(|g| !g.options.is_empty()),
        _ => ctl.enabled,
    };
    let label = match drawn {
        Drawn::Unsupported => c.label.clone(),
        Drawn::Select => ctl
            .selected
            .as_ref()
            .and_then(|s| s.texts.first())
            .unwrap_or(&ctl.label)
            .clone(),
        // The picks on one line, cut to the button's width.
        Drawn::Popover | Drawn::Picker => match &ctl.selected {
            Some(s) if !s.texts.is_empty() => s.texts.join(", "),
            _ => ctl.label.clone(),
        },
        _ => ctl.label.clone(),
    };
    let (b, hover) = look(c, drawn, label, key.clone(), t);
    if !live {
        let b = clickable(b, hover, DISABLED).opacity(CONTROL_DISABLED_OPACITY);
        return if c.press.is_some() || ctl.busy {
            b
        } else {
            tip(b, NOT_YET, "")
        };
    }
    if let Some(ControlPress {
        id, rev, button, ..
    }) = c.press
    {
        return clickable(
            b,
            hover,
            Some(move |s: &mut State| s.command(Command::PressEphemeral { id, rev, button })),
        )
        .press_on_return();
    }
    let (pane, ts) = (owner.pane, owner.ts.to_string());
    if drawn == Drawn::Button {
        if let Some(link) = ctl.link.clone() {
            return clickable(
                b,
                hover,
                Some(move |_: &mut State, tx: &mut Tx| {
                    let _ = tx.open_url(&link);
                }),
            )
            .press_on_return();
        }
        let ctl = ctl.clone();
        return clickable(
            b,
            hover,
            Some(move |s: &mut State| s.use_control(Some((pane, ts.clone())), &ctl, Choice::Press)),
        )
        .press_on_return();
    }
    let ctl = ctl.clone();
    if drawn == Drawn::Picker {
        return clickable(
            b,
            hover,
            Some(move |s: &mut State, tx: &mut Tx| {
                s.open_app_picker(Some((pane, ts.clone())), &key, &ctl, tx);
            }),
        )
        .press_on_return();
    }
    if drawn == Drawn::Popover {
        return clickable(
            b,
            hover,
            Some(move |s: &mut State, tx: &mut Tx| {
                s.open_control_popover(Some((pane, ts.clone())), &key, &ctl, tx);
            }),
        )
        .press_on_return();
    }
    clickable(
        b,
        hover,
        Some(move |s: &mut State, tx: &mut Tx| {
            s.open_control_menu(pane, &ts, &key, &ctl, tx.press_point().is_none());
        }),
    )
    .press_on_return()
}

/// The element of `c` without what a press does, and its hover fill.
fn look(c: &ControlRow, drawn: Drawn, label: String, key: String, t: &Theme) -> (El, Color) {
    let style = if drawn == Drawn::Unsupported {
        c.style
    } else {
        c.control.style
    };
    let (fill, color, hover) = match style {
        ControlStyle::Default => (t.pane_bg, t.text_strong, t.hover_pane),
        ControlStyle::Primary => (t.primary_bg, Color::WHITE, t.hover_send),
        ControlStyle::Danger => (t.danger, Color::WHITE, t.hover_send),
    };
    let base = row().key(key).role("button").radius(SMALL.radius);
    let words = |weight: f32, color: Color| {
        text(label.clone())
            .font(TextStyle::new(SMALL.font, weight).lh(SMALL.font * 1.3))
            .color(color)
            .truncate()
            .min_w(0.0)
            .shrink()
    };
    let select = matches!(drawn, Drawn::Select | Drawn::Popover | Drawn::Picker)
        || (drawn == Drawn::Unsupported && matches!(c.kind, ControlKind::Select));
    let b = if drawn == Drawn::Overflow {
        base.label(label.clone())
            .size(SMALL.h, SMALL.h)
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
    /// Sends `choice` of `control`, after its confirm when it has one.
    pub(super) fn use_control(
        &mut self,
        owner: Option<(super::Pane, String)>,
        control: &Control,
        choice: Choice,
    ) {
        let (Some(id), Some(stamp)) = (control.id.clone(), control.stamp) else {
            return;
        };
        let command = Command::UseControl { id, stamp, choice };
        match &control.confirm {
            Some(c) => {
                self.confirm_use = Some(PendingUse {
                    owner,
                    confirm: c.clone(),
                    command,
                    cancel: None,
                });
            }
            None => self.command(command),
        }
    }
}
