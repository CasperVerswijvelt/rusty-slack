//! The generic popover menu. A caller builds a [`Menu`] (items, an anchor) and opens it with
//! `State::open_menu`; this module draws it, runs its keys and closes it. One level of submenu
//! opens to the side on hover or Right. A menu appears at once and fades out over `Motion::SHORT`.
//!
//! Keys: Up and Down move over the enabled items (wrapping), Enter runs the item, Right opens a
//! submenu, Left closes it, Esc closes the menu, a letter moves in a list of choices. A pointer hover moves the key highlight: one highlight.

use super::menu_peek::{self as peek, Peek};
use super::{
    Pane, State,
    attachments::spans,
    bounds,
    clickable::{DISABLED, clickable},
    icons,
    rail::count_pill,
    switcher::appear_now,
    theme::*,
};
use rune::{Color, El, Icon, Key, KeyEvent, Mods, TextStyle, Tx, col, icon, row, spacer, text};
use rune_kit::{FloatingPlacement, Placement};
use slack_core::Span;
use std::sync::Arc;

/// What an item does when picked.
pub(super) type Action = Arc<dyn Fn(&mut State, &mut Tx)>;

/// What a right click on an item does, with where to put the menu that replaces this one: the
/// pointer, or for the Menu key and Shift+F10 where this one hangs.
pub(super) type Secondary = Arc<dyn Fn(&mut State, Anchor, &mut Tx)>;

/// One row of a menu: an item, a separator or a submenu parent. Without an action (and without
/// a submenu) an item is disabled.
pub(super) struct Item {
    key: String,
    label: String,
    hint: Option<String>,
    /// A red count at the right edge; 0 draws none.
    count: u32,
    icon: Option<&'static Icon>,
    danger: bool,
    /// `Some` for an item that is ticked or not.
    checked: Option<bool>,
    action: Option<Action>,
    secondary: Option<Secondary>,
    sub: Vec<Item>,
    separator: bool,
    header: bool,
    /// An app's text and description, drawn in place of the label.
    rich: Option<(Vec<Span>, Option<Vec<Span>>)>,
    /// Why a disabled item is disabled, as its tooltip.
    tip: Option<String>,
}

impl Item {
    /// A disabled item until [`Item::on`] gives it an action. `key` is its element key.
    pub(super) fn new(key: impl Into<String>, label: impl Into<String>) -> Item {
        Item {
            key: key.into(),
            label: label.into(),
            hint: None,
            count: 0,
            icon: None,
            danger: false,
            checked: None,
            action: None,
            secondary: None,
            sub: Vec::new(),
            separator: false,
            header: false,
            rich: None,
            tip: None,
        }
    }

    /// As [`Item::on`] when `live`, else the item stays disabled.
    pub(super) fn on_if(self, live: bool, action: impl Fn(&mut State, &mut Tx) + 'static) -> Item {
        match live {
            true => self.on(action),
            false => self,
        }
    }

    pub(super) fn separator() -> Item {
        Item {
            separator: true,
            ..Item::new("", "")
        }
    }

    /// A heading row: not an item, never highlighted.
    pub(super) fn header(label: impl Into<String>) -> Item {
        Item {
            header: true,
            ..Item::new("", label)
        }
    }

    /// The shortcut hint, or any text, at the right edge.
    pub(super) fn hint(mut self, hint: impl Into<String>) -> Item {
        self.hint = Some(hint.into());
        self
    }

    /// The red count at the right edge.
    pub(super) fn count(mut self, count: u32) -> Item {
        self.count = count;
        self
    }

    /// An icon before the label.
    pub(super) fn icon(mut self, icon: &'static Icon) -> Item {
        self.icon = Some(icon);
        self
    }

    /// Danger style (red label).
    pub(super) fn danger(mut self) -> Item {
        self.danger = true;
        self
    }

    /// A check mark at the right edge: the current choice of a group.
    pub(super) fn checked(mut self, checked: bool) -> Item {
        self.checked = Some(checked);
        self
    }

    /// `text` with a smaller line under it, each cut to the menu's width.
    pub(super) fn rich(mut self, text: Vec<Span>, description: Option<Vec<Span>>) -> Item {
        self.rich = Some((text, description));
        self
    }

    /// The tooltip of an item that is disabled.
    pub(super) fn tip(mut self, tip: impl Into<String>) -> Item {
        self.tip = Some(tip.into());
        self
    }

    /// Runs `f` when picked; the menu closes first.
    pub(super) fn on(mut self, f: impl Fn(&mut State, &mut Tx) + 'static) -> Item {
        self.action = Some(Arc::new(f));
        self
    }

    /// The item's own menu, opened by `f` in place of this one.
    pub(super) fn secondary(mut self, f: impl Fn(&mut State, Anchor, &mut Tx) + 'static) -> Item {
        self.secondary = Some(Arc::new(f));
        self
    }

    /// Makes the item open `items` to the side. One level only.
    pub(super) fn submenu(mut self, items: Vec<Item>) -> Item {
        self.sub = items;
        self
    }

    fn enabled(&self) -> bool {
        !self.separator && !self.header && (self.action.is_some() || !self.sub.is_empty())
    }
}

/// Where a menu sits.
#[derive(Clone)]
pub(super) enum Anchor {
    /// Beside the element keyed `key`.
    Element {
        key: String,
        placement: Placement,
        gap: f32,
    },
    /// At a window point (a right click), kept inside the window.
    Point(f32, f32),
}

/// An open menu and its highlight.
pub(super) struct Menu {
    key: String,
    anchor: Anchor,
    items: Vec<Item>,
    /// The top-level item with the key highlight, or whose submenu is open.
    hot: Option<usize>,
    sub_open: bool,
    sub_hot: Option<usize>,
    /// The message the menu belongs to, so it closes with the message.
    owner: Option<(Pane, String)>,
    /// What the app's control showed when its menu opened.
    stamp: Option<slack_core::interact::Stamp>,
    /// The sidebar row or section the menu is about: it keeps its hover fill while the menu is open.
    target: Option<String>,
    /// A fixed surface width.
    width: Option<f32>,
    /// The items scroll inside this height.
    max_h: Option<f32>,
    /// A letter moves to the next item that starts with it.
    letters: bool,
    /// Of the sidebar or the rail: about none of the conversations.
    of_sidebar: bool,
    by_key: bool,
    /// The navigations sent to core before it opened.
    asked: u64,
    /// It outlived a switch, and a click opened it: dismissing it gives the box the focus.
    outlived: bool,
    /// What a screen reader calls it.
    name: Option<&'static str>,
    /// Where it scrolls: the height that shows half a row at its end.
    pub(super) peek: Peek,
}

impl Menu {
    /// The key of the element the menu hangs from, `None` for a menu at a point.
    pub(super) fn anchor_key(&self) -> Option<&str> {
        match &self.anchor {
            Anchor::Element { key, .. } => Some(key),
            Anchor::Point(..) => None,
        }
    }

    /// `key` is the surface's element key.
    pub(super) fn new(key: &str, anchor: Anchor, items: Vec<Item>) -> Menu {
        Menu {
            key: key.to_string(),
            anchor,
            items,
            hot: None,
            sub_open: false,
            sub_hot: None,
            owner: None,
            stamp: None,
            target: None,
            width: None,
            max_h: None,
            letters: false,
            of_sidebar: false,
            by_key: false,
            asked: 0,
            outlived: false,
            name: None,
            peek: Peek::default(),
        }
    }

    /// How many top-level rows it has.
    pub(super) fn len(&self) -> usize {
        self.items.len()
    }

    /// The ticked top-level item, or else the highlighted one: its row and key.
    pub(super) fn chosen(&self) -> Option<(usize, &str)> {
        let ticked = self.items.iter().position(|i| i.checked == Some(true));
        let at = ticked.or(self.hot)?;
        Some((at, self.items[at].key.as_str()))
    }

    pub(super) fn named(mut self, name: &'static str) -> Menu {
        self.name = Some(name);
        self
    }

    pub(super) fn width(mut self, w: f32) -> Menu {
        self.width = Some(w);
        self
    }

    pub(super) fn max_height(mut self, h: f32) -> Menu {
        self.max_h = Some(h);
        self
    }

    /// Opened by a key: the first enabled item starts highlighted, so Enter runs it.
    pub(super) fn keyed(mut self) -> Menu {
        self.by_key = true;
        self.step(true);
        self
    }

    /// Opened by a key on a list of choices: starts at the ticked one, and takes letters.
    pub(super) fn choice(mut self) -> Menu {
        self.letters = true;
        self.hot = (self.items.iter()).position(|i| i.checked == Some(true) && i.enabled());
        if self.hot.is_none() {
            self.step(true);
        }
        self
    }

    pub(super) fn of_sidebar(mut self) -> Menu {
        self.of_sidebar = true;
        self
    }

    pub(super) fn target(mut self, id: &str) -> Menu {
        self.target = Some(id.to_string());
        self
    }

    pub(super) fn owned_by(mut self, pane: Pane, ts: &str) -> Menu {
        self.owner = Some((pane, ts.to_string()));
        self
    }

    pub(super) fn stamped(mut self, stamp: Option<slack_core::interact::Stamp>) -> Menu {
        self.stamp = stamp;
        self
    }

    pub(super) fn stamp(&self) -> Option<slack_core::interact::Stamp> {
        self.stamp
    }

    /// An overflow menu of an app message.
    pub(super) fn is_block_menu(&self) -> bool {
        self.key == super::controls::BLOCK_MENU
    }

    /// The open menu belongs to message `ts` of `pane`.
    pub(super) fn is_for(&self, pane: Pane, ts: &str) -> bool {
        self.owner
            .as_ref()
            .is_some_and(|o| o.0 == pane && o.1 == ts)
    }

    /// The message the menu belongs to.
    pub(super) fn owner(&self) -> Option<&(Pane, String)> {
        self.owner.as_ref()
    }

    /// The list the keys move in: the open submenu, else the top level.
    fn list(&self) -> &[Item] {
        match self.hot.and_then(|h| self.items.get(h)) {
            Some(parent) if self.sub_open => &parent.sub,
            _ => &self.items,
        }
    }

    fn cur(&self) -> Option<usize> {
        if self.sub_open {
            self.sub_hot
        } else {
            self.hot
        }
    }

    fn set_cur(&mut self, i: Option<usize>) {
        if self.sub_open {
            self.sub_hot = i;
        } else {
            self.hot = i;
        }
    }

    /// Up or Down: the next enabled item, wrapping.
    fn step(&mut self, down: bool) {
        let n = self.list().len();
        let mut i = self.cur();
        for _ in 0..n {
            let next = match (i, down) {
                (None, true) => 0,
                (None, false) => n - 1,
                (Some(i), true) => (i + 1) % n,
                (Some(i), false) => (i + n - 1) % n,
            };
            i = Some(next);
            if self.list()[next].enabled() {
                self.set_cur(i);
                return;
            }
        }
    }

    /// Moves to the next enabled item that starts with `typed`, wrapping; false without one.
    fn step_to(&mut self, typed: &str) -> bool {
        let typed = typed.to_lowercase();
        let list = self.list();
        let from = self.cur().map_or(0, |i| i + 1);
        let next = (from..list.len())
            .chain(0..from)
            .find(|&i| list[i].enabled() && list[i].label.to_lowercase().starts_with(&typed));
        if next.is_some() {
            self.set_cur(next);
        }
        next.is_some()
    }

    /// Opens the submenu of `top`, with its first enabled item highlighted when keys asked.
    fn open_sub(&mut self, top: usize, by_key: bool) {
        self.hot = Some(top);
        self.sub_open = true;
        self.sub_hot = None;
        if by_key {
            self.step(true);
        }
    }

    fn item_at(&self, at: (usize, Option<usize>)) -> Option<&Item> {
        let top = self.items.get(at.0)?;
        match at.1 {
            Some(j) => top.sub.get(j),
            None => Some(top),
        }
    }
}

impl State {
    /// Opens `menu`, replacing any open one.
    pub(super) fn open_menu(&mut self, mut menu: Menu) {
        menu.asked = self.ws().map_or(0, |w| w.core.navigations());
        self.open.menu_return = None;
        self.open.box_next = false;
        self.menu = Some(menu);
    }

    /// Opens a menu that may scroll, scrolled to its choice.
    pub(super) fn open_menu_at_choice(&mut self, menu: Menu, tx: &mut Tx) {
        if let Some((_, key)) = menu.chosen() {
            tx.scroll_into_view(key.to_string());
        }
        self.open_menu(menu);
    }

    /// Whether the open menu's surface key is `key`.
    pub(super) fn menu_is_keyed(&self, key: &str) -> bool {
        self.menu.as_ref().is_some_and(|m| m.key == key)
    }

    /// Closes the open menu when its surface key is `key`.
    pub(super) fn close_menu_keyed(&mut self, key: &str) {
        if self.menu.as_ref().is_some_and(|m| m.key == key) {
            self.menu = None;
        }
    }

    /// The navigation `by` selected another conversation under the open menu, which closes. A
    /// sidebar menu stays when `by` was asked for before it opened: core answered late. One
    /// nobody asked for has no newer `by` than the view before.
    pub(super) fn menu_under_switch(&mut self, by: u64) {
        let before = self.view.selected_by;
        (self.menu).take_if(|m| !(m.of_sidebar && before < by && by <= m.asked));
        if let Some(m) = &mut self.menu {
            // Else the focus goes back to the row a click before it was on.
            m.outlived = !m.by_key;
        }
    }

    /// Esc or a press outside. A pick does not come here: what it does takes the focus itself.
    fn dismiss_menu(&mut self) {
        self.open.box_next = self.menu.as_ref().is_some_and(|m| m.outlived);
        self.close_menu_to_row();
    }

    fn give_box_the_focus(&mut self, tx: &mut Tx) {
        if std::mem::take(&mut self.open.box_next) && self.menu.is_none() && !self.modal_open() {
            tx.focus("composer-input", false);
        }
    }

    /// The sidebar row or section the open menu is about.
    pub(super) fn menu_target(&self) -> Option<&str> {
        self.menu.as_ref()?.target.as_deref()
    }

    /// The open menu belongs to message `ts` of `pane`.
    pub(super) fn menu_is_for(&self, pane: Pane, ts: &str) -> bool {
        self.menu.as_ref().is_some_and(|m| m.is_for(pane, ts))
    }

    /// A press on the item at `at` (top-level index, submenu index): a submenu parent opens its
    /// submenu, any other enabled item closes the menu and runs.
    fn menu_press(&mut self, at: (usize, Option<usize>), tx: &mut Tx) {
        let Some(m) = self.menu.as_mut() else {
            return;
        };
        let Some(item) = m.item_at(at) else {
            return;
        };
        if at.1.is_none() && !item.sub.is_empty() {
            m.open_sub(at.0, false);
            return;
        }
        let Some(action) = item.action.clone() else {
            return;
        };
        self.close_menu_to_row();
        action(self, tx);
    }

    /// The item's own menu replaces this one, at `point` or where this one hangs.
    fn menu_secondary(
        &mut self,
        at: (usize, Option<usize>),
        point: Option<(f32, f32)>,
        tx: &mut Tx,
    ) {
        let Some(m) = self.menu.as_ref() else {
            return;
        };
        let Some(open) = m.item_at(at).and_then(|i| i.secondary.clone()) else {
            return;
        };
        let anchor = point.map_or_else(|| m.anchor.clone(), |(x, y)| Anchor::Point(x, y));
        self.menu = None;
        open(self, anchor, tx);
    }

    /// The pointer entered the item at `at`: it takes the highlight. A submenu parent opens, another
    /// top-level item closes the submenu.
    fn menu_hover(&mut self, at: (usize, Option<usize>)) {
        let Some(m) = self.menu.as_mut() else {
            return;
        };
        match at {
            (top, None) if !m.items[top].sub.is_empty() => m.open_sub(top, false),
            (top, None) => {
                m.hot = Some(top);
                m.sub_open = false;
                m.sub_hot = None;
            }
            (_, Some(j)) => m.sub_hot = Some(j),
        }
    }

    /// A key while a menu is open. It takes the menu's keys, whatever has the focus.
    pub(super) fn menu_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Some(m) = self.menu.as_mut() else {
            return false;
        };
        let own_menu = (ev.key == Key::ContextMenu && ev.mods == Mods::NONE)
            || (ev.key == Key::Function(10) && ev.mods == Mods::SHIFT);
        if own_menu {
            let at = match (m.hot, m.sub_open) {
                (Some(h), false) => Some((h, None)),
                (Some(h), true) => m.sub_hot.map(|j| (h, Some(j))),
                (None, _) => None,
            };
            if let Some(at) = at {
                self.menu_secondary(at, None, tx);
            }
            return true;
        }
        let tab = ev.key == Key::Tab && (ev.mods == Mods::NONE || ev.mods == Mods::SHIFT);
        if ev.mods != Mods::NONE && !tab {
            return false;
        }
        // The highlighted row stays in view in a menu that scrolls.
        let reveal = |m: &Menu, tx: &mut Tx| {
            if let Some(i) = m.cur() {
                tx.scroll_into_view(m.list()[i].key.clone());
            }
        };
        match &ev.key {
            Key::Escape => self.dismiss_menu(),
            Key::Down | Key::Up | Key::Tab => {
                m.step(ev.key == Key::Down || (tab && ev.mods == Mods::NONE));
                reveal(m, tx);
            }
            Key::Text(typed) if m.letters && m.step_to(typed) => reveal(m, tx),
            Key::Right => {
                if let Some(h) = m.hot.filter(|&h| !m.sub_open && !m.items[h].sub.is_empty()) {
                    m.open_sub(h, true);
                }
            }
            Key::Left => {
                m.sub_open = false;
                m.sub_hot = None;
            }
            Key::Enter => {
                let at = match (m.hot, m.sub_open.then_some(m.sub_hot).flatten()) {
                    (Some(h), sub) if !m.sub_open || sub.is_some() => Some((h, sub)),
                    _ => None,
                };
                if let Some(at) = at {
                    if at.1.is_none() && !m.items[at.0].sub.is_empty() {
                        m.open_sub(at.0, true);
                    } else {
                        self.menu_press(at, tx);
                    }
                }
            }
            _ => return false,
        }
        // The highlight is the menu's own: no focus ring beside it.
        if self.menu.is_some() {
            tx.blur();
        }
        true
    }
}

/// The menu and, beside its parent item, the open submenu.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let m = s.menu.as_ref()?;
    let items = m.items.iter().enumerate().map(|(i, item)| {
        // With the pointer or keys in the submenu, its item is the one highlight.
        let hot = m.hot == Some(i) && !(m.sub_open && m.sub_hot.is_some());
        peek::row(item_el(s, item, (i, None), hot, t), i, item.separator)
    });
    let mut surface = bounds::surface(surface(&m.key, t));
    if let Some(name) = m.name {
        surface = surface.label(name);
    }
    if let Some(w) = m.width {
        surface = surface.w(w);
    }
    // Always a scrolling list: a menu taller than the room left in the window scrolls.
    let list = col().key(format!("{}-list", m.key)).w_full();
    let list = peek::list(list, m.max_h, m.peek.height(s.frame.window_h));
    surface = surface.child(bounds::scrolling(list.children(items)));
    if let Some(parent) = m.hot.filter(|_| m.sub_open).map(|h| (h, &m.items[h])) {
        let sub =
            self::surface(&format!("{}-sub", m.key), t).children(
                parent.1.sub.iter().enumerate().map(|(j, item)| {
                    item_el(s, item, (parent.0, Some(j)), m.sub_hot == Some(j), t)
                }),
            );
        // Flush with the parent menu's edge (the row ends one padding inside it) and the first
        // item level with the parent row (the surface starts one padding above it).
        let placed = FloatingPlacement::new(Placement::RightStart)
            .gap(-MENU_PAD)
            .apply(col().child(sub.mt(-MENU_PAD)), &parent.1.key);
        surface = surface.child(appear_now(placed));
    }
    if m.key == "upload-menu" {
        surface = surface.children(s.plus_cover());
    }
    // Esc and a press outside close it.
    // What a sidebar menu held goes once it is gone, a frame on: by then the list knows
    // whether the pointer is over it.
    let surface = surface
        .modal(true, |s: &mut State| s.dismiss_menu())
        // Before Rune's own Tab, which would move the focus and leave the highlight.
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            ev.key == Key::Tab && s.menu_key(ev, tx)
        })
        .on_unmount(|_: &mut State, tx: &mut Tx| {
            tx.after_presented(|s: &mut State, _, tx: &mut Tx| {
                s.give_box_the_focus(tx);
                s.sidebar_menu_closed(tx);
                s.release_hold(tx);
                s.release_side_hold(tx);
                tx.animated();
            });
        });
    let placed = match &m.anchor {
        Anchor::Element {
            key,
            placement,
            gap,
        } => FloatingPlacement::new(*placement)
            .gap(*gap)
            .apply(surface, key),
        Anchor::Point(x, y) => FloatingPlacement::new(Placement::BottomStart)
            .gap(0.0)
            .apply_rect(surface, [*x, *y, 0.0, 0.0]),
    };
    Some(appear_now(placed))
}

pub(super) fn surface(key: &str, t: &Theme) -> El {
    col()
        .key(key.to_string())
        .role("menu")
        .min_w(MENU_MIN_W)
        .padding(MENU_PAD)
        .radius(MENU_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
}

/// The rule between two groups of items.
pub(super) fn separator(t: &Theme) -> El {
    col()
        .w_full()
        .py(z(4.0))
        .child(hairline(t.divider).w_full())
}

/// A heading over a group of items.
pub(super) fn heading(label: &str, t: &Theme) -> El {
    row()
        .w_full()
        .h(MENU_ITEM_H)
        .px(MENU_ITEM_PAD_X)
        .center_y()
        .child(
            text(label.to_string())
                .font(TextStyle::new(SIDEBAR_FONT, 700.0))
                .color(t.text_strong)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
}

fn item_el(s: &State, item: &Item, at: (usize, Option<usize>), hot: bool, t: &Theme) -> El {
    if item.header {
        return heading(&item.label, t);
    }
    if item.separator {
        return separator(t);
    }
    let color = match (hot, item.danger) {
        (true, _) => t.send_text,
        (false, true) => t.danger,
        (false, false) => t.text_strong,
    };
    let font = TextStyle::new(SIDEBAR_FONT, 400.0);
    let two_lines = matches!(&item.rich, Some((_, Some(_))));
    let mut line = row()
        .key(item.key.clone())
        .role("menuitem")
        .w_full()
        .px(MENU_ITEM_PAD_X)
        .gap(if item.icon.is_some() {
            MENU_ICON_GAP
        } else {
            z(16.0)
        })
        .radius(MENU_ITEM_RADIUS)
        .center_y()
        .no_focus_ring()
        .children(item.icon.map(|g| icon(g, MENU_ICON).color(color)));
    line = if two_lines {
        line.min_h(MENU_ITEM_H).py(z(4.0))
    } else {
        line.h(MENU_ITEM_H)
    };
    line = match &item.rich {
        None => line.child(text(item.label.clone()).font(font).color(color)),
        Some((words, description)) => {
            let one_line = |list: &[Span], font: TextStyle, color: Color| {
                let lines = spans(s, &slack_core::one_line(list), t).into_iter();
                lines.map(move |e| e.font(font).color(color).max_lines(1))
            };
            let small = TextStyle::new(SIDEBAR_FONT - z(1.0), 400.0);
            let under = if hot { t.send_text } else { t.text_tertiary };
            let column = col()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .children(one_line(words, font, color))
                .children(description.iter().flat_map(|d| one_line(d, small, under)));
            line.child(column)
        }
    };
    if let Some(hint) = &item.hint {
        line = line.child(spacer()).child(
            text(hint.clone())
                .font(TextStyle::new(SIDEBAR_FONT - z(1.0), 400.0))
                .color(if hot { t.send_text } else { t.text_tertiary }),
        );
    }
    if item.count > 0 {
        let badge = count_pill(format!("{}-badge", item.key), item.count, t);
        line = line.child(spacer()).child(badge);
    }
    if let Some(on) = item.checked {
        line = line.role("menuitemcheckbox").checked(on);
    }
    if item.checked == Some(true) {
        // A rich item's column already takes the room.
        if item.rich.is_none() {
            line = line.child(spacer());
        }
        line = line.child(icon(&icons::CHECK, z(12.0)).color(color));
    }
    if !item.sub.is_empty() {
        line = line
            .child(spacer())
            .child(icon(&icons::CHEVRON_RIGHT, z(12.0)).color(if hot {
                t.send_text
            } else {
                t.text_tertiary
            }));
    }
    // One highlight for keys and pointer: a hover moves the key index. Unsourced, Slack menu item
    // highlight: solid `accent_blue` with white text.
    if !item.sub.is_empty() {
        line = line.has_popup(rune::HasPopup::Menu);
    }
    // The keys stay with the menu: a screen reader is on the highlighted item.
    if hot {
        line = line.fill(t.accent_blue).a11y_focused();
    }
    if !item.enabled() {
        let line = clickable(line, Color::TRANSPARENT, DISABLED);
        return match &item.tip {
            Some(tip) => super::tooltip::tip(line, tip.clone(), Vec::new()),
            None => line,
        };
    }
    let mut line = clickable(
        line,
        Color::TRANSPARENT,
        Some(move |s: &mut State, tx: &mut Tx| s.menu_press(at, tx)),
    );
    if item.secondary.is_some() {
        line = line.on_secondary_press(move |s: &mut State, p, tx: &mut Tx| {
            s.menu_secondary(at, Some((p.x, p.y)), tx)
        });
    }
    line.on_hover_change(move |s: &mut State, inside: bool, _: &mut Tx| {
        if inside {
            s.menu_hover(at);
        }
    })
}

/// Test seams: a menu with a separator, a disabled item, a danger item and a submenu, whose
/// actions send recognisable commands.
#[cfg(feature = "test-support")]
impl State {
    /// Opens the demo menu at window point `at`.
    pub fn open_demo_menu(&mut self, at: (f32, f32)) {
        use slack_core::Command;
        let send = |id: &'static str| {
            move |s: &mut State, _: &mut Tx| s.command(Command::OpenChannel(id.to_string()))
        };
        let items = vec![
            Item::new("demo-alpha", "Alpha")
                .hint("Cmd+A")
                .on(send("alpha")),
            Item::separator(),
            Item::new("demo-beta", "Beta"),
            Item::new("demo-more", "More").submenu(vec![
                Item::new("demo-sub-one", "Sub one").on(send("sub-one")),
                Item::new("demo-sub-off", "Sub off"),
                Item::new("demo-sub-two", "Sub two").on(send("sub-two")),
            ]),
            Item::new("demo-danger", "Delete")
                .danger()
                .on(send("delete")),
        ];
        self.open_menu(Menu::new("demo-menu", Anchor::Point(at.0, at.1), items));
    }

    /// Whether a menu is open.
    pub fn menu_open(&self) -> bool {
        self.menu.is_some()
    }
}
