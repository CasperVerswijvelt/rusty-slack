//! The menu of an app's overflow or single select, in the shared popover menu.

use super::{BLOCK_MENU, NOT_YET};
use crate::ui::{
    Pane, State,
    menu::{Anchor, Item, Menu},
    theme::*,
};
use rune_kit::Placement;
use slack_core::interact::Choice;
use slack_core::interact::control::{Control, Kind};

impl State {
    /// Opens the options of `control`, drawn at `key`. Opened by a key, the first option starts
    /// highlighted.
    pub(super) fn open_control_menu(
        &mut self,
        pane: Pane,
        ts: &str,
        key: &str,
        control: &Control,
        by_key: bool,
    ) {
        let overflow = control.kind == Kind::Overflow;
        let chosen = match control.selected.as_ref().map(|s| &s.choice) {
            Some(Choice::Options(keys)) => keys.first().copied(),
            _ => None,
        };
        let mut items = Vec::new();
        let mut i = 0;
        for group in &control.groups {
            if let Some(heading) = &group.heading {
                items.push(Item::header(heading.clone()));
            }
            for o in &group.options {
                let checked = chosen == Some(o.key);
                let item = Item::new(format!("{key}-option-{i}"), "")
                    .rich(o.text.clone(), o.description.clone())
                    .checked(checked);
                i += 1;
                let item = match o.link.clone() {
                    Some(url) => item.on(move |_, tx| {
                        let _ = tx.open_url(&url);
                    }),
                    None if o.enabled => {
                        let (control, ts) = (control.clone(), ts.to_string());
                        let choice = Choice::Options(vec![o.key]);
                        item.on(move |s, _| {
                            // Picking what is chosen changes nothing, so nothing is asked.
                            if !checked || overflow {
                                s.use_control(Some((pane, ts.clone())), &control, choice.clone());
                            }
                        })
                    }
                    None => item.tip(NOT_YET),
                };
                items.push(item);
            }
        }
        let anchor = Anchor::Element {
            key: key.to_string(),
            placement: Placement::BottomStart,
            gap: MENU_GAP,
        };
        let mut menu = Menu::new(BLOCK_MENU, anchor, items)
            .owned_by(pane, ts)
            .max_height(CONTROL_MENU_MAX_H);
        if !overflow {
            menu = menu.width(CONTROL_MENU_W);
        }
        self.open_menu(if by_key { menu.keyed() } else { menu });
    }
}
