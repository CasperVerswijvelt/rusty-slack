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
        owner: Option<(Pane, &str)>,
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
                let item = Item::new(format!("{key}-option-{i}"), "")
                    .rich(o.text.clone(), o.description.clone())
                    .checked(chosen == Some(o.key));
                i += 1;
                let item = match o.link.clone() {
                    Some(url) => item.on(move |_, tx| {
                        let _ = tx.open_url(&url);
                    }),
                    None if o.enabled => {
                        let control = control.clone();
                        let owner = owner.map(|(pane, ts)| (pane, ts.to_string()));
                        let (choice, key) = (Choice::Options(vec![o.key]), key.to_string());
                        item.on(move |s, _| {
                            s.use_control(owner.clone(), &key, &control, choice.clone());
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
            .stamped(control.stamp)
            .max_height(CONTROL_MENU_MAX_H);
        if let Some((pane, ts)) = owner {
            menu = menu.owned_by(pane, ts);
        }
        if !overflow {
            menu = menu.width(CONTROL_MENU_W);
        }
        self.open_menu(if by_key { menu.keyed() } else { menu });
    }
}
