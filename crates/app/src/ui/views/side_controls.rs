//! The DMs and Activity lists' controls: the Unreads switch and the kinds menu in the header,
//! the "Find a DM" field, and what a list shows when a filter leaves nothing.

use super::super::{
    State,
    clickable::clickable,
    empty, icons,
    menu::{Anchor, Item, Menu},
    modal,
    sidebar::header_button,
    switch,
    theme::*,
};
use super::side_hold::{self, SIDE_MENU};
use rune::{
    Color, El, IntoPressHandler, Key, KeyEvent, Mods, TextStyle, Tx, col, edit_access_opt, icon,
    row, text, text_input,
};
use rune_kit::Placement;
use slack_core::{ActivityKind, Command, SideChoice, ViewData, ViewKind};

pub(super) const FIELD_KEY: &str = "dm-find";
const KINDS_KEY: &str = "side-kinds";
const SWITCH: (f32, f32) = (z(26.0), z(15.0));

const KINDS: [(&str, &str, ActivityKind); 3] = [
    ("mentions", "Mentions", ActivityKind::Mention),
    ("threads", "Threads", ActivityKind::Thread),
    ("reactions", "Reactions", ActivityKind::Reaction),
];

/// The controls at the right of a side list's header, left of compose.
pub(super) fn header(s: &State, data: &ViewData, t: &Theme) -> Vec<El> {
    let mut out = Vec::new();
    if matches!(data.kind, ViewKind::Dms | ViewKind::Activity(_)) {
        out.push(unreads_switch(s, data, t));
    }
    if data.kind == ViewKind::Activity(slack_core::ActivityFilter::All) {
        out.push(kinds_button(data, t));
    }
    out
}

/// "Unreads" and a small switch; disabled until the list is there.
fn unreads_switch(s: &State, data: &ViewData, t: &Theme) -> El {
    let shown = side_hold::unreads(data);
    let on = s.side_flip.or(shown).unwrap_or(false);
    let dms = data.kind == ViewKind::Dms;
    let fill = if on { t.accent_blue } else { t.checkbox_border };
    let (fill, edge) = t.switch_on_sidebar(fill);
    let out = row()
        .key("side-unreads")
        .role("switch")
        .label("Unreads")
        .checked(on)
        .h(z(24.0))
        .gap(z(3.0))
        .center_y()
        .radius(SIDEBAR_ROW_RADIUS)
        .child(
            text("Unreads")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.sidebar_text),
        )
        .child(switch::track("side-unreads", on, SWITCH, fill).border(1.0, edge));
    let action = shown.map(|_| move |s: &mut State| s.set_side_unreads(dms, !on));
    clickable(t.on_sidebar(out), t.hover_sidebar, action).press_on_return()
}

/// The All tab's kinds menu button, marked while a kind is off.
fn kinds_button(data: &ViewData, t: &Theme) -> El {
    let kinds = data.activity().map(|l| l.kinds);
    let vips = data.activity().is_some_and(|l| l.vip_only);
    let some = kinds.is_some_and(|k| ActivityKind::ALL.iter().any(|a| !k.has(*a)));
    let on = some || vips;
    let (color, fill, hover) = if on {
        (
            t.sidebar_selected_text,
            t.sidebar_selected_bg,
            Color::TRANSPARENT,
        )
    } else {
        (t.sidebar_text_unread, Color::TRANSPARENT, t.hover_sidebar)
    };
    let name = if some {
        "Choose what Activity shows, some kinds are hidden"
    } else if vips {
        "Choose what Activity shows, only your VIPs"
    } else {
        "Choose what Activity shows"
    };
    let button = header_button(KINDS_KEY, name)
        .has_popup(rune::HasPopup::Menu)
        .a11y_selected(on)
        .fill(fill)
        .child(icon(&icons::FILTER_20, COMPOSE_ICON_SIZE).color(color));
    let action = kinds.map(|_| |s: &mut State| s.open_kinds_menu());
    clickable(t.on_sidebar(button), hover, action).press_on_return()
}

/// The "Find a DM" field, under the header.
pub(super) fn find_field(s: &State, t: &Theme) -> El {
    // The field's ring is drawn on the sidebar; what is inside is on its own pane fill.
    let ring = Theme {
        focus_ring: t.for_sidebar().focus_ring,
        ..*t
    };
    let field = text_input(&s.dm_query, TextStyle::new(SIDEBAR_FONT, 400.0))
        .key(FIELD_KEY)
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        .color(t.text_body)
        .placeholder("Find a DM", t.text_tertiary)
        .no_focus_ring()
        .label("Find a DM")
        .on_edit_opt(edit_access_opt(|s: &mut State| Some(&mut s.dm_query)))
        .on_focus_change(|s: &mut State, focused: bool, _: &mut Tx| {
            // Keys typed here are not a focused message's.
            if focused {
                s.open.msg_focus = None;
            }
        })
        .on_input_change(|s: &mut State, _: &mut Tx| s.drop_side_holds())
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let clears = ev.mods == Mods::NONE && ev.key == Key::Escape;
            if clears && !s.dm_query.text.is_empty() {
                s.clear_dm_query();
                return true;
            }
            false
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.open_first_dm());
    let clear = (!s.dm_query.text.is_empty()).then_some(|s: &mut State| s.clear_dm_query());
    col()
        .w_full()
        .pb(z(6.0))
        .child(field_box(field, "dm-find-clear", clear, &ring))
}

/// The frame of a list's search field: the magnifier, `field` and, with `clear`, its x.
pub(super) fn field_box<M>(
    field: El,
    clear_key: &'static str,
    clear: Option<impl IntoPressHandler<M>>,
    t: &Theme,
) -> El {
    let mut out = row()
        .w_full()
        .h(z(30.0))
        .px(z(8.0))
        .gap(z(6.0))
        .center_y()
        .radius(SIDEBAR_ROW_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.composer_border)
        .focus_within_ring(z(0.8), 0.0, t.focus_ring)
        .child(icon(&icons::SEARCH, z(12.0)).color(t.text_tertiary))
        .child(field);
    if let Some(action) = clear {
        let x = row()
            .key(clear_key)
            .role("button")
            .label("Clear search")
            .size(z(20.0), z(20.0))
            .radius(SIDEBAR_ROW_RADIUS)
            .center()
            .child(icon(&icons::CLOSE_16, z(12.0)).color(t.text_secondary));
        // The field keeps the focus.
        out = out.child(clickable(x, t.hover_pane, Some(action)).focusable(false));
    }
    out
}

/// The reason a filtered list is empty and the button that clears that filter, then `more`.
pub(super) fn filtered(
    line: String,
    button: &str,
    clear: impl Fn(&mut State) + 'static,
    more: Option<El>,
    t: &Theme,
) -> El {
    filtered_to(line, button, move |s, _| clear(s), more, t)
}

/// [`filtered`] whose button says where the focus goes, as it goes with what it did.
pub(super) fn filtered_to(
    line: String,
    button: &str,
    clear: impl Fn(&mut State, &mut Tx) + 'static,
    more: Option<El>,
    t: &Theme,
) -> El {
    empty::block("side-filtered")
        .px(SIDE_ROW_PAD_X)
        .gap(SEARCH_HEADER_GAP)
        .child(empty::line(
            line,
            TextStyle::new(SIDEBAR_FONT, 400.0),
            t.sidebar_text,
        ))
        .child(t.on_sidebar(modal::button(
            "side-clear-filter",
            button,
            modal::Kind::Outline,
            modal::SMALL,
            t,
            move |s: &mut State, tx: &mut Tx| clear(s, tx),
        )))
        .children(more)
}

/// Loads older Activity while a filter hides items.
pub(super) fn older_row(t: &Theme) -> El {
    let line = row()
        .key("activity-older")
        .role("button")
        .label("Show older activity")
        .w_full()
        .h(VIEW_MORE_H)
        .center()
        .radius(SIDEBAR_ROW_RADIUS)
        .child(
            text("Show older activity")
                .font(TextStyle::new(SECONDARY_FONT, 600.0))
                .color(t.sidebar_text_unread),
        );
    let action = |s: &mut State| s.command(Command::LoadMoreActivity);
    clickable(t.sidebar_row(line, false), t.hover_sidebar, Some(action))
        .w_full()
        .press_on_return()
}

impl State {
    /// Sets the Unreads switch of the DMs list (`dms`) or of Activity.
    pub(super) fn set_side_unreads(&mut self, dms: bool, on: bool) {
        self.side_flip = Some(on);
        let choice = if dms {
            SideChoice::DmsUnreads(on)
        } else {
            SideChoice::ActivityUnreads(on)
        };
        self.command(Command::SetSideChoice(choice));
    }

    /// Empties the "Find a DM" field; the list follows at once.
    pub(super) fn clear_dm_query(&mut self) {
        self.dm_query.clear();
        self.drop_side_holds();
    }

    /// Enter in the field: opens the first match drawn.
    fn open_first_dm(&mut self) {
        if self.dm_query.text.trim().is_empty() {
            return;
        }
        let Some(list) = self.view.side.as_ref().and_then(|d| d.dm_list()) else {
            return;
        };
        let visible = list.visible(&self.dm_query.text, &self.side_hold.held);
        let Some(&first) = visible.rows.first() else {
            return;
        };
        let id = list.rows[first].id.clone();
        self.command(Command::OpenChannel(id));
    }

    /// Ticks every kind again.
    pub(super) fn show_all_kinds(&mut self) {
        let Some(kinds) = self.activity_list().map(|l| l.kinds) else {
            return;
        };
        for kind in ActivityKind::ALL.into_iter().filter(|k| !kinds.has(*k)) {
            let choice = SideChoice::ActivityKind { kind, on: true };
            self.command(Command::SetSideChoice(choice));
        }
    }

    /// Mentions, Threads and Reactions, ticked while shown (the last one cannot go), then
    /// "VIP".
    fn open_kinds_menu(&mut self) {
        let Some((kinds, vips)) = self.activity_list().map(|l| (l.kinds, l.vip_only)) else {
            return;
        };
        let mut items: Vec<Item> = KINDS
            .iter()
            .map(|&(slug, label, kind)| {
                let on = kinds.has(kind);
                let item = Item::new(format!("kind-{slug}"), label).checked(on);
                if kinds.is_last(kind) {
                    return item.tip("At least one kind stays shown");
                }
                item.on(move |s, _| {
                    let choice = SideChoice::ActivityKind { kind, on: !on };
                    s.command(Command::SetSideChoice(choice));
                })
            })
            .collect();
        items.push(Item::separator());
        items.push(Item::new("kind-vip", "VIP").checked(vips).on(move |s, _| {
            let choice = SideChoice::ActivityVipOnly(!vips);
            s.command(Command::SetSideChoice(choice));
        }));
        let anchor = Anchor::Element {
            key: KINDS_KEY.into(),
            placement: Placement::BottomEnd,
            gap: MENU_GAP,
        };
        self.open_menu(Menu::new(SIDE_MENU, anchor, items));
    }
}
