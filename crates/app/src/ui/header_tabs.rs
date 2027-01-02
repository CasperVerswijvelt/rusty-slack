//! The header's tabs row (Messages, Files and links, Pins, "+") and what of it moves into the
//! header menu in a narrow pane. Which tabs, and their order, is the conversation's
//! `slack_core::TabLayout`.

use super::{
    Pane, State,
    channel_header::KEBAB_KEY,
    clickable::clickable,
    fit::measured,
    icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    pins,
    theme::*,
};
use rune::{El, Icon, IntoPressHandler, TextStyle, Tx, el, icon, row, text};
use rune_kit::Placement;
use slack_core::{ChannelTab, HeaderTab};
use std::time::Duration;

pub(super) const TABS_ROW_H: f32 = 41.0;
const TAB_PAD: f32 = 10.0;
const TAB_LEFT: f32 = 18.0;
const TAB_LABEL_GAP: f32 = 4.0;
const PLUS_GLYPH: f32 = 14.0;
const TAB_GAP: f32 = 4.0;
const TAB_GLYPH: f32 = 16.0;
const TAB_FONT: f32 = 14.5;
const UNDERLINE: f32 = 2.0;
const TAB_ADD_KEY: &str = "header-tab-add";
const TABS_ROW_KEY: &str = "header-tabs-row";

fn tab_key(tab: HeaderTab) -> &'static str {
    match tab {
        HeaderTab::Messages => "header-tab-messages",
        HeaderTab::Files => "header-tab-files",
        HeaderTab::Pins => pins::BUTTON_KEY,
    }
}

pub(super) fn tab_glyph(tab: HeaderTab) -> &'static Icon {
    match tab {
        HeaderTab::Messages => &icons::REPLY_16,
        HeaderTab::Files => &icons::FILES_16,
        HeaderTab::Pins => &icons::PIN_16,
    }
}

impl State {
    /// The tabs of the conversation, in its order.
    fn header_tabs(&self, pane: Pane) -> Vec<HeaderTab> {
        self.conv(pane).tabs.shown(self.files_tab(pane))
    }

    /// How many of those tabs, and "+" after them, fit the pane: the rest are in the header
    /// menu. Messages always shows.
    fn tabs_shown(&self, pane: Pane) -> usize {
        if self.tabs_folded(pane) {
            return 0;
        }
        let w = self.fit.get(TABS_ROW_KEY);
        let avail = if w > 0.0 {
            (w - TAB_LEFT).max(0.001)
        } else {
            0.0
        };
        let tabs = self.header_tabs(pane).into_iter();
        let keys: Vec<&str> = tabs.map(tab_key).chain([TAB_ADD_KEY]).collect();
        self.fit.leading(&keys, TAB_GAP, avail).max(1)
    }

    /// Whether `key` is that of a tab the conversation no longer shows.
    pub(super) fn tab_gone(&self, key: &str, pane: Pane) -> bool {
        let shown = self.header_tabs(pane);
        [HeaderTab::Files, HeaderTab::Pins]
            .into_iter()
            .any(|t| tab_key(t) == key && !shown.contains(&t))
    }

    /// A low window folds the tabs row and the bookmarks bar, and the header menu holds what
    /// they did. Not under "Files and links": its tab is the way back.
    pub(super) fn tabs_folded(&self, pane: Pane) -> bool {
        self.frame.low.get().tabs && !self.files_tab(pane)
    }

    /// Focus on a tab or a bookmark that a low window folded goes to the composer.
    pub(super) fn focus_left_header(&mut self, pane: Pane, within: bool) {
        if !within && self.tabs_folded(pane) {
            self.focus_composer(pane);
        }
    }

    /// Where the Pins popover hangs: from the tab, else from the menu button.
    pub(super) fn pins_anchor(&self, pane: Pane) -> (&'static str, Placement) {
        let tabs = self.header_tabs(pane);
        let at = tabs.iter().position(|t| *t == HeaderTab::Pins);
        if at.is_some_and(|i| i < self.tabs_shown(pane)) {
            (pins::BUTTON_KEY, Placement::BottomStart)
        } else {
            (KEBAB_KEY, Placement::BottomEnd)
        }
    }

    /// The header menu's items for the tabs a narrow pane left out.
    pub(super) fn hidden_tab_items(&self, pane: Pane) -> Vec<Item> {
        let mut items = Vec::new();
        // What the narrow tabs row left out.
        let tabs = self.header_tabs(pane);
        let shown = self.tabs_shown(pane);
        // Messages is what shows without a tab.
        for tab in tabs.iter().skip(shown.max(1)) {
            match tab {
                HeaderTab::Messages => {}
                HeaderTab::Files => items.push(
                    Item::new("header-menu-files", tab.label())
                        .icon(&icons::FILES_16)
                        .on(move |s: &mut State, _: &mut Tx| {
                            s.show_channel_tab(pane, ChannelTab::Files)
                        }),
                ),
                HeaderTab::Pins => items.push(
                    Item::new("header-menu-pins", tab.label())
                        .icon(&icons::PIN)
                        .on(move |s: &mut State, tx: &mut Tx| s.toggle_pins_popover(pane, tx)),
                ),
            }
        }
        // "+" is after the tabs.
        if shown <= tabs.len() {
            items.extend(add_items(pane, self.bookmarks_change(pane)));
        }
        if self.tabs_folded(pane) {
            items.extend(self.folded_bookmarks_item(pane));
        }
        items
    }
}

pub(super) fn tabs_row(s: &State, pane: Pane, t: &Theme) -> El {
    let files = s.files_tab(pane);
    let pins_open = s.conv_ui(pane).pins_open.is_some();
    let order = s.header_tabs(pane);
    let build = |which: HeaderTab| {
        let (key, label, glyph) = (tab_key(which), which.label(), tab_glyph(which));
        match which {
            HeaderTab::Messages => tab(
                key,
                label,
                glyph,
                Some(!files),
                Some(move |s: &mut State| s.show_channel_tab(pane, ChannelTab::Messages)),
                t,
            ),
            HeaderTab::Files => tab(
                key,
                label,
                glyph,
                Some(files),
                Some(move |s: &mut State| s.show_channel_tab(pane, ChannelTab::Files)),
                t,
            ),
            HeaderTab::Pins => {
                let press = move |s: &mut State, tx: &mut Tx| s.toggle_pins_popover(pane, tx);
                let pins =
                    tab(key, label, glyph, None, Some(press), t).has_popup(rune::HasPopup::Dialog);
                if pins_open {
                    pins.fill(t.hover_pane)
                } else {
                    pins
                }
            }
        }
    };
    // The two that swap what the pane shows are the tab list, with what stands between them; the
    // rest open something over it.
    let swaps = order.iter().rposition(|t| *t != HeaderTab::Pins);
    let in_list = swaps.map_or(0, |i| i + 1);
    let mut tabs = (order.iter())
        .map(|&which| (build(which), tab_key(which)))
        .chain([(add_tab(pane, t), TAB_ADD_KEY)])
        .take(s.tabs_shown(pane))
        .map(|(e, k)| measured(e, k));
    let list = row()
        .key("header-tablist")
        .role("tablist")
        .gap(TAB_GAP)
        .children(tabs.by_ref().take(in_list));
    // A narrow pane builds only the tabs that fit; Pins and "+" are then in the header menu.
    measured(row(), TABS_ROW_KEY)
        .w_full()
        .h(TABS_ROW_H)
        .pl(TAB_LEFT)
        .gap(TAB_GAP)
        .on_focus_within_change(move |s: &mut State, within, _: &mut Tx| {
            s.focus_left_header(pane, within)
        })
        .child(list)
        .children(tabs)
}

/// A tab: glyph and label. `selected` is `None` for one that opens something over the pane;
/// else the selected one has the underline.
fn tab<M>(
    key: &str,
    label: &'static str,
    glyph: &'static Icon,
    selected: Option<bool>,
    action: Option<impl IntoPressHandler<M>>,
    t: &Theme,
) -> El {
    let active = selected == Some(true);
    let ink = if active {
        t.text_strong
    } else {
        t.text_secondary
    };
    let weight = if active { 700.0 } else { 600.0 };
    let mut tab = row().key(key).role("button").label(label);
    if let Some(on) = selected {
        tab = tab.role("tab").a11y_selected(on);
    }
    clickable(
        tab.h(TABS_ROW_H)
            .px(TAB_PAD)
            .gap(TAB_LABEL_GAP)
            .radius(MODAL_BUTTON_RADIUS)
            .center_y()
            .child(icon(glyph, TAB_GLYPH).color(ink))
            .child(
                text(label)
                    .font(TextStyle::new(TAB_FONT, weight))
                    .color(ink),
            )
            .children(selected.map(|on| underline(key, on, t))),
        t.hover_pane,
        action,
    )
}

/// It stays in the tree and fades in and out.
fn underline(key: &str, on: bool, t: &Theme) -> El {
    el().key(format!("{key}-underline"))
        .h(UNDERLINE)
        .fill(t.tab_underline)
        .opacity(if on { 1.0 } else { 0.0 })
        .opacity_motion(Motion::fade(Motion::SHORT, Duration::ZERO))
        .pin(Some(0.0), None, Some(0.0), Some(0.0))
}

/// The "+" tab: its menu holds what can be added here, a bookmark or a folder, and "Edit tabs".
fn add_tab(pane: Pane, t: &Theme) -> El {
    let add = clickable(
        row()
            .key(TAB_ADD_KEY)
            .role("button")
            .label("Add a tab")
            .has_popup(rune::HasPopup::Menu)
            .h(TABS_ROW_H)
            .px(TAB_PAD)
            .radius(MODAL_BUTTON_RADIUS)
            .center()
            .child(icon(&icons::PLUS_14, PLUS_GLYPH).color(t.text_secondary)),
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.open_tab_add_menu(pane, tx.by_keys())),
    );
    add.press_on_return()
}

/// The items of "+": [`add_bookmark_items`], then "Edit tabs".
fn add_items(pane: Pane, live: bool) -> impl Iterator<Item = Item> {
    let edit = Item::new("header-edit-tabs", "Edit tabs")
        .icon(&icons::PENCIL)
        .on(move |s: &mut State, tx: &mut Tx| s.open_tabs_dialog(pane, tx));
    add_bookmark_items(pane, live).into_iter().chain([edit])
}

/// What can be added to the bookmarks bar; disabled unless `live`.
pub(super) fn add_bookmark_items(pane: Pane, live: bool) -> [Item; 2] {
    [
        Item::new("header-add-bookmark", "Add a bookmark")
            .icon(&icons::BOOKMARK)
            .on_if(live, move |s, tx| s.open_add_bookmark(pane, None, tx)),
        Item::new("header-add-folder", "Add a folder")
            .icon(&icons::FOLDER_16)
            .on_if(live, move |s, tx| s.open_add_folder(pane, tx)),
    ]
}

impl State {
    fn open_tab_add_menu(&mut self, pane: Pane, by_key: bool) {
        let anchor = Anchor::Element {
            key: TAB_ADD_KEY.into(),
            placement: Placement::BottomStart,
            gap: MENU_GAP,
        };
        let items = add_items(pane, self.bookmarks_change(pane)).collect();
        let menu = Menu::new("header-tab-add-menu", anchor, items);
        self.open_menu(if by_key { menu.keyed() } else { menu });
    }
}
