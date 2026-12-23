//! An app's checkboxes and radio buttons: a row per option, its description under it. Each press
//! goes to the app. The caller names the message that owns them, `None` for a dialog.

use super::{NOT_YET, PendingOwner};
use crate::ui::{
    State, attachments::spans, checkbox, clickable::DISABLED, clickable::clickable, theme::*,
    tooltip::tip,
};
use rune::{Color, El, FocusGroupAxis, TextStyle, col, row};
use slack_core::interact::control::{Control, Kind, OptionRow};

/// The group of `control`, keyed `key`.
pub(crate) fn group(
    s: &State,
    control: &Control,
    key: String,
    owner: PendingOwner,
    t: &Theme,
) -> El {
    let radio = control.kind == Kind::Radios;
    let options = control.groups.iter().flat_map(|g| &g.options);
    let rows = options.enumerate().map(|(i, o)| {
        let key = format!("{key}-option-{i}");
        option(s, control, o, key, owner.clone(), t)
    });
    let group = col()
        .key(key.clone())
        .role(if radio { "radiogroup" } else { "group" })
        .max_w_full()
        .min_w(0.0)
        .shrink()
        .gap(CONTROL_ROW_GAP)
        .items_start()
        .children(rows);
    // One Tab stop, the arrows move within.
    let group = if radio {
        group
            .focus_group()
            .focus_group_axis(FocusGroupAxis::Vertical)
    } else {
        group
    };
    if control.enabled {
        return group;
    }
    let group = group.opacity(CONTROL_DISABLED_OPACITY);
    if control.busy {
        group
    } else {
        tip(group, NOT_YET, "")
    }
}

fn option(
    s: &State,
    control: &Control,
    o: &OptionRow,
    key: String,
    owner: PendingOwner,
    t: &Theme,
) -> El {
    let radio = control.kind == Kind::Radios;
    let on = control.is_chosen(o.key);
    let mark = if radio {
        checkbox::radio(on, APP_CHECKBOX, t)
    } else {
        checkbox::checkbox(on, APP_CHECKBOX, t)
    };
    let lines = |list: &[slack_core::Span], size: f32, color: Color| {
        let lines = spans(s, list, t).into_iter();
        lines.map(move |e| e.font(TextStyle::new(size, 400.0)).color(color))
    };
    let words = col()
        .shrink()
        .min_w(0.0)
        .children(lines(&o.text, BODY_FONT, t.text_strong))
        .children(
            o.description
                .iter()
                .flat_map(|d| lines(d, SECONDARY_FONT, t.text_tertiary)),
        );
    let line = row()
        .key(key)
        .role(if radio { "radio" } else { "checkbox" })
        .label(o.name.clone())
        .checked(on)
        .max_w_full()
        .gap(CHECKBOX_GAP)
        .items_start()
        .radius(CHECKBOX_RADIUS)
        .child(row().pt(APP_CHECKBOX_TOP).child(mark))
        .child(words);
    if !control.enabled || !o.enabled {
        return clickable(line, Color::TRANSPARENT, DISABLED);
    }
    let (control, choice) = (control.clone(), control.pressed(o.key));
    // The box is the control: no hover fill. The chosen radio stays as it is.
    clickable(
        line,
        Color::TRANSPARENT,
        Some(move |s: &mut State| {
            if let Some(choice) = choice.clone() {
                s.use_control(owner.clone(), &control, choice);
            }
        }),
    )
    .press_on_return()
}
