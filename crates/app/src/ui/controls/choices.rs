//! An app's checkboxes and radio buttons: a row per option, its description under it. Where each
//! choice goes to the app at once, the arrows only move between radios, else they choose. The
//! caller names the message that owns them, `None` for a dialog.

use super::{NOT_YET, PendingOwner};
use crate::ui::{
    State,
    attachments::spans,
    checkbox,
    clickable::{DISABLED, clickable, grown, waiting},
    theme::*,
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
    reports: bool,
    t: &Theme,
) -> El {
    let radio = control.kind == Kind::Radios;
    let group_key = key.clone();
    let options = control.groups.iter().flat_map(|g| &g.options);
    let rows = options.enumerate().map(|(i, o)| {
        let key = format!("{key}-option-{i}");
        option(s, control, o, key, (owner.clone(), &group_key), t)
    });
    let group = col()
        .key(key.clone())
        .role(if radio { "radiogroup" } else { "group" })
        .label(control.label.clone())
        .max_w_full()
        .min_w(0.0)
        .shrink()
        .gap(CONTROL_ROW_GAP)
        .items_start()
        .children(rows);
    // One Tab stop, the arrows move within.
    let mut group = if radio {
        group
            .focus_group()
            .focus_group_axis(FocusGroupAxis::Vertical)
    } else {
        group
    };
    // A choice goes to the app at once: an arrow must not make one.
    if radio && reports {
        group = group.no_focus_follows();
    }
    if control.enabled {
        return group;
    }
    let group = group.opacity(CONTROL_DISABLED_OPACITY);
    if control.busy {
        group
    } else {
        tip(group, NOT_YET, Vec::new())
    }
}

fn option(
    s: &State,
    control: &Control,
    o: &OptionRow,
    key: String,
    (owner, anchor): (PendingOwner, &str),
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
    let target = row()
        .key(key)
        .role(if radio { "radio" } else { "checkbox" })
        .label(o.name.clone())
        .checked(on)
        .max_w_full()
        .radius(CHECKBOX_RADIUS);
    let line = row()
        .shrink()
        .min_w(0.0)
        .gap(CHECKBOX_GAP)
        .items_start()
        .child(row().pt(APP_CHECKBOX_TOP).child(mark))
        .child(words);
    // A press area of 24 pt, reaching into the gap between rows.
    let grow = (0.0, z(2.4));
    if control.busy && o.enabled {
        return waiting(grown(target, line, grow));
    }
    if !control.enabled || !o.enabled {
        return clickable(grown(target, line, grow), Color::TRANSPARENT, DISABLED);
    }
    let (control, choice) = (control.clone(), control.pressed(o.key));
    let anchor = anchor.to_string();
    // The box is the control: no hover fill.
    clickable(
        grown(target, line, grow),
        Color::TRANSPARENT,
        Some(move |s: &mut State| {
            s.use_control(owner.clone(), &anchor, &control, choice.clone());
        }),
    )
    .press_on_return()
}
