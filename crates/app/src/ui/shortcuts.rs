//! The list of keyboard shortcuts (Cmd+/): a modal with a find field over the sections of
//! `slack_core::shortcuts`, which also decides the keys, so the list cannot go stale.

use super::edit_flow::Return;
use super::workspace_menu::{Press, menu_row, pressable};
use super::{State, empty, icons, list_counts, modal, switcher::fade_through, theme::*};
use rune::{
    El, Key, KeyEvent, Mods, ScrollPos, ScrollSpec, TextEdit, TextStyle, Tx, col, edit_access_opt,
    row, spacer, text, text_input,
};
use slack_core::shortcuts::{self, Action, Platform, Row, Section, WindowAction};

/// Key of the find field: focused on open.
const INPUT_KEY: &str = "shortcuts-find";
/// Key of the scrolling list, and of what it holds.
const LIST_KEY: &str = "shortcuts-list";
const ROWS_KEY: &str = "shortcuts-rows";

const W: f32 = z(560.0);
/// The modal is as tall as the window less this, up to `MAX_H`.
const WINDOW_GAP: f32 = 64.0;
const MAX_H: f32 = 640.0;
const ROW_H: f32 = 32.0;
const FONT: f32 = 14.0;
const HEADING_FONT: f32 = 13.0;
const CAP_FONT: f32 = 12.5;
const NOTE_FONT: f32 = 12.5;
const CAP_H: f32 = z(22.0);
/// What an arrow key scrolls.
const STEP: f32 = 2.0 * ROW_H;

/// The open list.
pub(super) struct ShortcutsUi {
    query: TextEdit,
    /// The field that had the focus: it gets it back on close.
    from: Return,
    /// Where the list is scrolled to.
    offset: f32,
}

impl State {
    /// Cmd+/: opens the list, or closes it. False over another modal: then it does nothing.
    pub(super) fn toggle_shortcuts(&mut self, tx: &mut Tx) -> bool {
        if self.shortcut_list.is_some() {
            self.close_shortcuts();
            return true;
        }
        let Some(from) = self.begin_modal() else {
            return false;
        };
        self.shortcut_list = Some(ShortcutsUi {
            query: TextEdit::default(),
            from,
            offset: 0.0,
        });
        tx.focus(INPUT_KEY, true);
        true
    }

    fn close_shortcuts(&mut self) {
        if let Some(list) = self.shortcut_list.take() {
            self.restore_focus(list.from);
        }
    }

    /// The shortcuts found, while the find field has the keys.
    pub(super) fn shortcuts_listed(&self) -> Option<(usize, bool)> {
        let list = self.shortcut_list.as_ref().filter(|l| l.query.focused)?;
        let sections = shortcuts::sections(
            Platform::here(),
            self.settings.enter,
            self.settings.up_arrow,
            &list.query.text,
        );
        Some((sections.iter().map(|s| s.rows.len()).sum(), false))
    }

    /// The find field's keys: Esc and Cmd+/ close, the arrows and Page keys scroll.
    fn shortcuts_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let toggles = super::keys::window_action(ev) == Some(WindowAction::Shortcuts);
        if toggles || (ev.mods == Mods::NONE && ev.key == Key::Escape) {
            self.close_shortcuts();
            return true;
        }
        let Some(at) = self.shortcut_list.as_ref().map(|l| l.offset) else {
            return false;
        };
        if ev.mods != Mods::NONE {
            return false;
        }
        match ev.key {
            Key::Up => tx.scroll_to_y(LIST_KEY, (at - STEP).max(0.0)),
            Key::Down => tx.scroll_to_y(LIST_KEY, at + STEP),
            Key::PageUp => tx.scroll_page(LIST_KEY, -1),
            Key::PageDown => tx.scroll_page(LIST_KEY, 1),
            _ => return false,
        }
        true
    }

    /// The workspace menu's item: the menu gives way to the list.
    fn shortcuts_from_menu(&mut self, tx: &mut Tx) {
        self.rail_menu = None;
        self.toggle_shortcuts(tx);
    }
}

/// The workspace menu's "Keyboard shortcuts" item, with its key.
pub(super) fn menu_item(t: &Theme) -> El {
    let keys = shortcuts::label(Platform::here(), Action::Window(WindowAction::Shortcuts));
    let row = menu_row("workspace-menu-shortcuts")
        .role("menuitem")
        .gap(z(16.0))
        .radius(MENU_ITEM_RADIUS)
        .child(
            text("Keyboard shortcuts")
                .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(
            text(keys)
                .font(TextStyle::new(SIDEBAR_FONT, 400.0))
                .color(t.text_secondary),
        );
    let open: Press = State::shortcuts_from_menu;
    pressable(row, Some(open), t)
}

/// The modal and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme, window_h: f32) -> Option<El> {
    let list = s.shortcut_list.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text("Keyboard shortcuts")
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child(modal::glyph_button(
            "shortcuts-close",
            "Close",
            &icons::CLOSE,
            t,
            State::close_shortcuts,
        ));
    let field = text_input(&list.query, TextStyle::new(FONT, 400.0))
        .key(INPUT_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Find a shortcut", t.text_tertiary)
        .no_focus_ring()
        .label("Find a shortcut")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.shortcut_list.as_mut().map(|l| &mut l.query)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| s.shortcuts_key(ev, tx));
    let field = list_counts::counted(field, |_, tx| tx.scroll_to_y(LIST_KEY, 0.0));
    let find = modal::search_field(field, t);
    let sections = shortcuts::sections(
        Platform::here(),
        s.settings.enter,
        s.settings.up_arrow,
        &list.query.text,
    );
    let (id, content) = if sections.is_empty() {
        ("none", nothing_found(t))
    } else {
        ("rows", rows(&sections, t))
    };
    let scroller = col()
        .key(LIST_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .on_scroll_offset_state(|s: &mut State, pos: ScrollPos, tx: &mut Tx| {
            if let Some(l) = &mut s.shortcut_list {
                l.offset = pos.offset[1];
            }
            tx.live_only();
        })
        .child(fade_through(id, content).w_full());
    let surface = col()
        .key("shortcuts")
        .role("dialog")
        .label("Keyboard shortcuts")
        .w(W)
        .h((window_h - WINDOW_GAP).min(MAX_H))
        .radius(MODAL_RADIUS)
        .fill(t.pane_bg)
        .border(z(0.8), t.popup_ring)
        .shadow(18.0, 48.0, t.modal_shadow)
        .child(
            col()
                .w_full()
                .px(MODAL_PAD_X)
                .pt(MODAL_TITLE_TOP)
                .pb(12.0)
                .gap(z(14.0))
                .child(title)
                .child(find),
        )
        .child(hairline(t.divider).w_full())
        .child(scroller);
    Some(modal::layer(
        "shortcuts-scrim",
        None,
        true,
        t,
        surface,
        State::close_shortcuts,
    ))
}

fn rows(sections: &[Section], t: &Theme) -> El {
    let mut all = col().key(ROWS_KEY).w_full().px(MODAL_PAD_X).pb(12.0);
    for section in sections {
        let mut head = col().w_full().pt(z(16.0)).pb(z(4.0)).gap(z(2.0)).child(
            text(section.title)
                .role("heading")
                .font(TextStyle::new(HEADING_FONT, 900.0))
                .color(t.text_secondary),
        );
        if let Some(note) = &section.note {
            head = head.child(
                text(note.clone())
                    .font(TextStyle::new(NOTE_FONT, 400.0))
                    .color(t.text_tertiary)
                    .wrap()
                    .w_full(),
            );
        }
        all = all.child(head);
        all = all.children(section.rows.iter().map(|r| line(section.title, r, t)));
    }
    all
}

/// The label on the left, a keycap per chord on the right.
fn line(section: &str, r: &Row, t: &Theme) -> El {
    let caps = r.keys.iter().map(|k| {
        row()
            .h(CAP_H)
            .min_w(CAP_H)
            .px(z(6.0))
            .radius(z(5.0))
            .border(z(0.8), t.composer_border)
            .center()
            .child(
                text(k.clone())
                    .font(TextStyle::new(CAP_FONT, 700.0))
                    .color(t.text_strong),
            )
    });
    row()
        .key(format!("shortcut-{section}-{}", r.label))
        .role("listitem")
        .label(format!("{}: {}", r.label, r.keys.join(", ")))
        .w_full()
        .min_h(ROW_H)
        .py(z(3.0))
        .gap(z(12.0))
        .center_y()
        .child(
            col().grow(1.0).min_w(0.0).child(
                text(r.label.clone())
                    .font(TextStyle::new(FONT, 400.0))
                    .color(t.text_body)
                    .wrap()
                    .w_full(),
            ),
        )
        .child(row().gap(z(6.0)).shrink_by(0.0).children(caps))
}

fn nothing_found(t: &Theme) -> El {
    empty::block("shortcuts-empty")
        .grow(0.0)
        .h(ROW_H * 4.0)
        .child(empty::line(
            "No shortcuts match",
            TextStyle::new(FONT, 400.0),
            t.text_tertiary,
        ))
}
