//! The menus of the rail: More, with the tabs and the sidebar's top items that are not on screen,
//! and Create new.

use super::{Nav, glyph};
use crate::ui::{
    State, icons,
    menu::{Anchor, Item, Menu},
    prefs,
    theme::*,
};
use rune::{El, Tx};
use rune_kit::Placement;
use slack_core::{RailTab, TopItem, TopSlot, ViewKind};
use std::mem::discriminant;

/// `e`, a rail control or the rail, with the rail's menu on a right click and the menu key.
pub(super) fn with_rail_menu(e: El) -> El {
    e.on_secondary_press(|s: &mut State, p, _: &mut Tx| s.open_rail_menu((p.x, p.y)))
}

impl State {
    /// The rail's own menu: what it shows, and where that is chosen.
    fn open_rail_menu(&mut self, at: (f32, f32)) {
        let icons_only = self.settings.rail_icons_only;
        let items = vec![
            Item::new("rail-menu-icons", "Show icons only")
                .checked(icons_only)
                .on(move |s, _| s.change_settings(|set| set.rail_icons_only = !icons_only)),
            Item::separator(),
            Item::new("rail-menu-prefs", "Navigation preferences").on(|s, tx| {
                s.open_prefs_at(prefs::NAVIGATION);
                s.blur_if_search_closed(tx);
            }),
        ];
        self.open_menu(Menu::new("rail-menu", Anchor::Point(at.0, at.1), items).of_sidebar());
    }

    /// The More menu beside the rail's More item (Ctrl+0, Alt+0 off macOS): the tabs hidden
    /// from the rail or folded for its height, then the views that have no item of their own.
    pub(in crate::ui) fn open_more_menu(&mut self) {
        let open = |kind: ViewKind| move |s: &mut State, _: &mut Tx| s.open_view(kind);
        let nav = Nav::new(self);
        let view = self.view.clone();
        let hidden = |slot| {
            let items = view.hidden_top_items.iter();
            items.clone().find(|i| TopSlot::of(i.kind) == Some(slot))
        };
        // The open view is checked, as the current choice.
        let shown = self.view_kind().or_else(|| self.side_kind());
        let at = |kind: ViewKind| {
            let same = |open: ViewKind| discriminant(&open) == discriminant(&kind);
            // Scheduled is a tab of "Drafts & sent".
            let drafts = matches!(kind, ViewKind::Drafts(_));
            shown.is_some_and(|open| same(open) || (drafts && open == ViewKind::Scheduled))
        };
        let mut items: Vec<Item> = (nav.hidden.iter())
            .map(|&tab| {
                Item::new(format!("more-{}", tab.id()), tab.label())
                    .icon(glyph(tab).outline)
                    .count(nav.count(tab))
                    .checked(at(tab.view()))
                    .on(open(tab.view()))
            })
            .collect();
        if !items.is_empty() {
            items.push(Item::separator());
        }
        items.extend([
            marked(
                Item::new("more-unreads", TopSlot::Unreads.label()).icon(&icons::UNREADS),
                hidden(TopSlot::Unreads),
            )
            .checked(at(ViewKind::Unreads))
            .on(open(ViewKind::Unreads)),
            marked(
                Item::new("more-threads", TopSlot::Threads.label()).icon(&icons::THREADS),
                hidden(TopSlot::Threads),
            )
            .checked(at(ViewKind::Threads))
            .on(open(ViewKind::Threads)),
        ]);
        // Later has its own entry above when its rail tab is under More.
        let later = hidden(TopSlot::Later).filter(|_| !nav.hidden.contains(&RailTab::Later));
        if let Some(item) = later {
            let entry =
                Item::new("more-top-later", TopSlot::Later.label()).icon(&icons::BOOKMARK_16);
            items.push(
                marked(entry, Some(item))
                    .checked(at(item.kind))
                    .on(open(item.kind)),
            );
        }
        if let Some(item) = hidden(TopSlot::Drafts) {
            let entry = Item::new("more-drafts", TopSlot::Drafts.label()).icon(&icons::PENCIL_16);
            items.push(
                marked(entry, Some(item))
                    .checked(at(item.kind))
                    .on(open(item.kind)),
            );
        }
        if let Some(item) = hidden(TopSlot::People) {
            let entry = Item::new("more-people", TopSlot::People.label()).icon(&icons::PEOPLE_16);
            let entry = marked(entry, Some(item)).checked(at(ViewKind::People));
            items.push(entry.on(|s, tx| s.open_people(tx)));
        }
        items.push(
            Item::new("more-browse", "Browse channels")
                .icon(&icons::CHANNELS)
                .on(|s, tx| s.open_browser(tx)),
        );
        let anchor = Anchor::Element {
            key: "rail-tile-More".into(),
            placement: Placement::RightStart,
            gap: z(8.0),
        };
        self.open_menu(
            Menu::new("rail-more-menu", anchor, items)
                .target(MORE_TARGET)
                .of_sidebar(),
        );
    }

    /// The Create new menu beside the rail's "+" above your avatar.
    pub(in crate::ui) fn open_create_menu(&mut self) {
        let items = vec![
            Item::new("create-message", "New message")
                .icon(&icons::COMPOSE)
                .on(|s, tx| s.open_new_message(tx)),
            Item::new("create-channel", "Create channel")
                .icon(&icons::CHANNELS)
                .on(|s, tx| s.open_create_channel(tx)),
        ];
        let anchor = Anchor::Element {
            key: "rail-create".into(),
            placement: Placement::RightEnd,
            gap: z(8.0),
        };
        self.open_menu(Menu::new("rail-create-menu", anchor, items).of_sidebar());
    }

    /// The More menu is open.
    pub(in crate::ui) fn more_menu_open(&self) -> bool {
        self.menu_target() == Some(MORE_TARGET)
    }
}

/// What the More menu is about: the rail item shows selected while it is open.
const MORE_TARGET: &str = "rail-more";

/// `entry` with the marks its hidden sidebar item would show: the mention count, a plain count,
/// or "New" for unread with neither.
fn marked(entry: Item, hidden: Option<&TopItem>) -> Item {
    match hidden {
        Some(i) if i.count > 0 => entry.count(i.count),
        Some(i) if i.plain > 0 => entry.hint(i.plain.to_string()),
        Some(i) if i.bold => entry.hint("New"),
        _ => entry,
    }
}
