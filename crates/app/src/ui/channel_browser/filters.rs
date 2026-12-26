//! The browser's row under the search field: how many channels, the type and sort menus and
//! "Hide my channels". Core filters and sorts; this sends the choice.

use super::{INPUT_KEY, LIST_KEY};
use crate::ui::{
    State, checkbox,
    clickable::clickable,
    icons,
    menu::{Anchor, Item, Menu},
    theme::*,
};
use rune::{Color, El, TextStyle, Tx, icon, row, spacer, text};
use rune_kit::Placement;
use slack_core::{BrowseChoices, BrowseKind, BrowseSort, Command};

const TYPE_KEY: &str = "browser-type";
const SORT_KEY: &str = "browser-sort";
const HIDE_KEY: &str = "browser-hide";
const H: f32 = 28.0;
const FONT: f32 = 13.0;
const BOX: f32 = 14.0;

impl State {
    /// Sends new choices: the list starts over at the top, the search text stays.
    fn browse_choose(&mut self, commands: Vec<Command>, tx: &mut Tx) {
        if let Some(b) = &mut self.browser {
            b.selected = 0;
        }
        tx.scroll_to_y(LIST_KEY, 0.0);
        for command in commands {
            self.command(command);
        }
    }

    /// "Clear filters" of an empty list: every type, your channels too.
    pub(super) fn browse_clear_filters(&mut self, tx: &mut Tx) {
        let all = Command::BrowseKindOf(BrowseKind::All);
        self.browse_choose(vec![all, Command::BrowseHideMine(false)], tx);
        tx.focus(INPUT_KEY, true);
    }

    fn browse_choices(&self) -> BrowseChoices {
        let browser = self.view.browser.as_ref();
        browser.map_or_else(BrowseChoices::default, |b| b.choices)
    }

    /// The menu of `button`. A choice gives the focus back to the button when keys made it,
    /// else to the search field.
    fn open_browse_menu(
        &mut self,
        button: &'static str,
        choices: Vec<(&'static str, bool, Command)>,
        by_key: bool,
    ) {
        let pick = move |s: &mut State, command, tx: &mut Tx| {
            s.browse_choose(vec![command], tx);
            tx.focus(if tx.by_keys() { button } else { INPUT_KEY }, true);
        };
        self.open_chooser_menu(button, Placement::BottomEnd, choices, by_key, pick);
    }

    /// The menu of the [`chooser`] keyed `button`: one ticked item per choice, `pick` takes
    /// the chosen one.
    pub(in crate::ui) fn open_chooser_menu<T: Clone + 'static>(
        &mut self,
        button: &'static str,
        placement: Placement,
        choices: Vec<(&'static str, bool, T)>,
        by_key: bool,
        pick: impl Fn(&mut State, T, &mut Tx) + Clone + 'static,
    ) {
        let items = choices
            .into_iter()
            .enumerate()
            .map(|(i, (label, on, choice))| {
                let pick = pick.clone();
                Item::new(format!("{button}-{i}"), label)
                    .checked(on)
                    .on(move |s: &mut State, tx: &mut Tx| pick(s, choice.clone(), tx))
            })
            .collect();
        let anchor = Anchor::Element {
            key: button.into(),
            placement,
            gap: MENU_GAP,
        };
        let menu = Menu::new(&format!("{button}-menu"), anchor, items).target(button);
        self.open_menu(if by_key { menu.keyed() } else { menu });
    }
}

/// A menu button: its choice and a caret.
pub(in crate::ui) fn chooser(
    key: &'static str,
    label: String,
    t: &Theme,
    open: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let button = row()
        .key(key)
        .role("button")
        .label(label.clone())
        .has_popup(rune::HasPopup::Menu)
        .h(H)
        .px(z(8.0))
        .gap(z(4.0))
        .radius(TOOLBAR_BUTTON_RADIUS)
        .center_y()
        .child(
            text(label)
                .font(TextStyle::new(FONT, 700.0))
                .color(t.text_secondary),
        )
        .child(icon(&icons::CHEVRON_DOWN_14, 14.0).color(t.text_secondary));
    clickable(button, t.hover_pane, Some(open))
}

pub(super) fn filter_row(s: &State, t: &Theme) -> El {
    let choices = s.browse_choices();
    let count = s.view.browser.as_ref().map_or("", |b| &b.count);
    let kind = chooser(TYPE_KEY, choices.kind.label().into(), t, |s, tx| {
        let now = s.browse_choices().kind;
        let items = BrowseKind::ALL
            .map(|k| (k.label(), k == now, Command::BrowseKindOf(k)))
            .to_vec();
        s.open_browse_menu(TYPE_KEY, items, tx.by_keys());
    });
    let sort_label = format!("Sort: {}", choices.sort.label());
    let sort = chooser(SORT_KEY, sort_label, t, |s, tx| {
        let now = s.browse_choices().sort;
        let items = BrowseSort::ALL
            .map(|k| (k.label(), k == now, Command::BrowseSortBy(k)))
            .to_vec();
        s.open_browse_menu(SORT_KEY, items, tx.by_keys());
    });
    let hide = choices.hide_mine;
    let toggle = row()
        .key(HIDE_KEY)
        .role("checkbox")
        .label("Hide my channels")
        .checked(hide)
        .h(H)
        .px(z(8.0))
        .gap(z(6.0))
        .radius(TOOLBAR_BUTTON_RADIUS)
        .center_y()
        .child(checkbox::checkbox(hide, BOX, t))
        .child(
            text("Hide my channels")
                .font(TextStyle::new(FONT, 400.0))
                .color(t.text_secondary),
        )
        .press_on_return();
    let toggle = clickable(
        toggle,
        Color::TRANSPARENT,
        Some(move |s: &mut State, tx: &mut Tx| {
            s.browse_choose(vec![Command::BrowseHideMine(!hide)], tx)
        }),
    );
    row()
        .key("browser-filters")
        .w_full()
        .gap(z(4.0))
        .center_y()
        .child(
            text(count.to_string())
                .font(TextStyle::new(FONT, 400.0))
                .color(t.text_tertiary),
        )
        .child(spacer())
        .child(kind)
        .child(sort)
        .child(toggle)
}
