//! What the filter rows of the search results and the Files view share: the chip, "Clear
//! filters", and the picker popover with its field and rows.

use super::{
    State, bounds, clickable::clickable, emoji_picker, icons, menu, pick_list,
    switcher::appear_now, theme::*,
};
use rune::{
    Color, El, IntoPressHandler, TextEdit, TextStyle, col, icon, row, spacer, text, text_input,
};
use rune_kit::{FloatingPlacement, Placement};

/// One filter as its chip draws it.
pub(super) struct Chip<'a> {
    pub(super) key: &'static str,
    pub(super) label: &'a str,
    pub(super) value: Option<&'a str>,
    pub(super) active: bool,
    /// A press switches it on and off: no menu, no x.
    pub(super) toggle: bool,
}

/// The wrapping line the chips stand on.
pub(super) fn chip_row(key: &'static str) -> El {
    row()
        .key(key)
        .w_full()
        .flex_wrap()
        .gap(SEARCH_CHIP_GAP)
        .center_y()
        .px(CHANNEL_TITLE_INSET)
        .py(SEARCH_CONTROLS_PAD_Y)
}

pub(super) fn words(label: String, weight: f32, color: Color) -> El {
    text(label)
        .font(TextStyle::new(SECONDARY_FONT, weight))
        .color(color)
        .truncate()
        .min_w(0.0)
        .shrink()
        .max_w(SEARCH_CHIP_TEXT_MAX_W)
}

/// A button the size of a chip.
pub(super) fn pill(key: impl Into<String>, name: String) -> El {
    row()
        .key(key.into())
        .role("button")
        .label(name)
        .h(SEARCH_CHIP_H)
        .radius(SEARCH_CHIP_H / 2.0)
        .gap(SEARCH_CHIP_ICON_GAP)
        .min_w(0.0)
        .center_y()
}

/// One filter: its button `{key}-open` and, once set, the x `{key}-clear`.
pub(super) fn chip<M, N>(
    c: Chip,
    press: impl IntoPressHandler<M>,
    clear: impl IntoPressHandler<N>,
    t: &Theme,
) -> El {
    let key = c.key;
    let shown = match c.value {
        Some(value) => format!("{}: {value}", c.label),
        None => c.label.to_string(),
    };
    let name = match (c.value, c.toggle) {
        (_, true) => c.label.to_string(),
        (Some(value), false) => format!("{} filter, {value}", c.label),
        (None, false) => format!("{} filter", c.label),
    };
    let clears = c.active && !c.toggle;
    let ink = if c.active {
        t.text_strong
    } else {
        t.text_secondary
    };
    let mut open = pill(format!("{key}-open"), name)
        .pl(SEARCH_CHIP_PAD_X)
        .pr(if clears {
            SEARCH_CHIP_ICON_GAP
        } else {
            SEARCH_CHIP_PAD_X
        })
        .shrink();
    if c.toggle {
        open = open.checked(c.active);
        if c.active {
            open = open.child(icon(&icons::CHECK, SEARCH_CHIP_ICON).color(ink));
        }
    }
    // The button's name says it.
    open = open.child(words(shown, if c.active { 700.0 } else { 600.0 }, ink).a11y_hidden());
    if !c.toggle && !c.active {
        open = open.child(icon(&icons::CHEVRON_DOWN_14, SEARCH_CHIP_ICON).color(ink));
    }
    let mut frame = row()
        .key(key)
        .max_w_full()
        .min_w(0.0)
        .radius(SEARCH_CHIP_H / 2.0)
        .border(
            HAIRLINE,
            if c.active {
                t.accent_blue
            } else {
                t.popup_ring
            },
        )
        .center_y()
        .child(clickable(open, t.hover_pane, Some(press)).press_on_return());
    if c.active {
        frame = frame.fill(t.mention_tint);
    }
    if clears {
        let label = format!("Clear {} filter", c.label);
        let x = pill(format!("{key}-clear"), label.clone())
            .help(label)
            .w(SEARCH_CHIP_H)
            .center()
            .child(icon(&icons::CLOSE_11, SEARCH_CHIP_CLOSE_ICON).color(t.text_secondary));
        frame = frame.child(clickable(x, t.hover_pane, Some(clear)).press_on_return());
    }
    frame
}

pub(super) fn clear_button<M>(key: &'static str, clear: impl IntoPressHandler<M>, t: &Theme) -> El {
    clickable(
        pill(key, "Clear filters".into())
            .px(SEARCH_CHIP_PAD_X)
            .child(words("Clear filters".into(), 600.0, t.link).a11y_hidden()),
        t.hover_pane,
        Some(clear),
    )
    .press_on_return()
}

/// The picker's search field; the caller wires its edits and keys.
pub(super) fn picker_input(
    field: &TextEdit,
    key: &'static str,
    hint: &'static str,
    t: &Theme,
) -> El {
    text_input(field, TextStyle::new(PICKER_SEARCH_FONT, 400.0))
        .key(key)
        .single_line()
        .min_w(0.0)
        .grow(1.0)
        .color(t.text_body)
        .placeholder(hint, t.text_tertiary)
        .no_focus_ring()
        .label(hint)
}

/// The picker: the field over its rows, "No matches" with `none`. Keys: surface and list.
pub(super) fn picker(
    (key, list_key): (&'static str, &'static str),
    label: &'static str,
    input: El,
    rows: Vec<El>,
    none: bool,
    t: &Theme,
) -> El {
    let mut list = col()
        .key(list_key)
        .role("listbox")
        .label(label)
        .w_full()
        .max_h(SEARCH_PICKER_LIST_H)
        .children(rows);
    if none {
        list = list.child(
            row().w_full().h(pick_list::ROW_H).center().child(
                text("No matches")
                    .font(TextStyle::new(SECONDARY_FONT, 400.0))
                    .color(t.text_tertiary),
            ),
        );
    }
    menu::surface(key, t)
        .role("dialog")
        .label(label)
        .w(SEARCH_PICKER_W)
        .gap(MENU_PAD)
        .child(emoji_picker::search_box(input, t))
        .child(bounds::scrolling(list))
}

/// A row of a picker: `current` is the one the arrows are on, `field_focused` whether the
/// search box has the keys.
pub(super) fn pick_row<M>(
    key: String,
    name: &str,
    lead: El,
    checked: bool,
    (current, field_focused): (bool, bool),
    action: impl IntoPressHandler<M>,
    t: &Theme,
) -> El {
    let line = pick_list::row_line(key)
        .label(slack_core::option_label(name, "", checked))
        .child(lead.a11y_hidden())
        .child(
            text(name.to_string())
                .font(TextStyle::new(pick_list::TEXT_SIZE, 400.0))
                .color(t.text_strong)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
        .child(spacer())
        .children(checked.then(|| icon(&icons::CHECK, z(12.0)).color(t.text_strong)));
    pick_list::option(line, current, field_focused, Some(action), t)
}

/// The row the arrows move to from `sel` of `len` (not 0), wrapping.
pub(super) fn step(sel: usize, len: usize, down: bool) -> usize {
    (sel + if down { 1 } else { len - 1 }) % len
}

/// `surface` under the element keyed `anchor`; Esc and a press outside run `close`.
pub(super) fn popover(surface: El, anchor: &str, close: impl Fn(&mut State) + 'static) -> El {
    let surface = bounds::surface(surface).modal(true, close);
    appear_now(
        FloatingPlacement::new(Placement::BottomStart)
            .gap(MENU_GAP)
            .apply(surface, anchor),
    )
}
