//! "Bulk manage conversations": a find field over the sidebar's
//! conversations with check boxes, and "Move to…" for the checked ones. What is listed, what a
//! filter keeps checked and what a move sends are `slack_core::BulkSelection`'s.

use super::edit_flow::Return;
use super::{
    State, avatar, checkbox,
    clickable::clickable,
    empty, icons, list_counts,
    menu::{Anchor, Item, Menu},
    modal::{self, Kind},
    switcher::fade_through,
    theme::*,
};
use rune::{
    El, FocusGroupAxis, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Spring, TextEdit, TextStyle,
    Tx, col, edit_access_opt, el, icon, row, spacer, text, text_input,
};
use rune_kit::Placement;
use slack_core::{
    BulkEntry, BulkSelection, BulkTarget, ChannelKind, ChannelRow, bulk_entries, bulk_sections,
    selected_label,
};
use std::borrow::Cow;
use std::rc::Rc;

/// Key of the find field: focused on open.
const FIND_KEY: &str = "bulk-find";
const LIST_KEY: &str = "bulk-list";
const MOVE_KEY: &str = "bulk-move";

const W: f32 = 520.0;
/// The modal is as tall as the window less this, up to `MAX_H`.
const WINDOW_GAP: f32 = 96.0;
const MAX_H: f32 = 640.0;
const ROW_H: f32 = 36.0;
const ROW_INSET: f32 = z(8.0);
const FONT: f32 = 15.0;
const META_FONT: f32 = 12.5;
const BOX: f32 = z(14.0);
const GLYPH: f32 = z(16.0);
/// The widest a section's name gets beside a conversation's.
const SECTION_MAX_W: f32 = 150.0;

/// The open dialog.
pub(super) struct BulkManage {
    query: TextEdit,
    checked: BulkSelection,
    /// The field that had the focus: it gets it back on close.
    from: Return,
}

impl State {
    /// "Bulk manage conversations": opens the dialog with nothing checked.
    pub(super) fn open_bulk_manage(&mut self, tx: &mut Tx) {
        let Some(from) = self.begin_modal() else {
            return;
        };
        self.bulk = Some(BulkManage {
            query: TextEdit::default(),
            checked: BulkSelection::default(),
            from,
        });
        tx.focus(FIND_KEY, true);
    }

    fn close_bulk_manage(&mut self) {
        if let Some(b) = self.bulk.take() {
            self.restore_focus(b.from);
        }
    }

    fn bulk_toggle(&mut self, id: &str, tx: &mut Tx) {
        if let Some(b) = &mut self.bulk {
            b.checked.toggle(id);
            let said = selected_label(self.bulk_checked().len());
            self.say_words(said, tx);
        }
    }

    /// The rows of the find field's list, while it has the keys.
    pub(super) fn bulk_listed(&self) -> Option<(usize, bool)> {
        let b = self.bulk.as_ref().filter(|b| b.query.focused)?;
        let rows = bulk_entries(&self.view.sections, &b.query.text).len();
        Some((rows, false))
    }

    fn bulk_checked(&self) -> Vec<String> {
        self.bulk
            .as_ref()
            .map_or_else(Vec::new, |b| b.checked.ids(&self.view.sections))
    }

    /// Sends the move of the checked ones to `target` and closes.
    fn bulk_move(&mut self, target: &BulkTarget) {
        let cmd = self
            .bulk
            .as_ref()
            .and_then(|b| b.checked.command(&self.view.sections, target));
        if let Some(cmd) = cmd {
            self.command(cmd);
            self.close_bulk_manage();
        }
    }

    /// The "Move to…" menu. A target that already holds every checked one is disabled.
    fn open_bulk_move_menu(&mut self) {
        let Some(b) = &self.bulk else {
            return;
        };
        let item = |key: String, label: String, target: BulkTarget| {
            let mut item = Item::new(key, label);
            if b.checked.command(&self.view.sections, &target).is_some() {
                item = item.on(move |s, _| s.bulk_move(&target));
            }
            item
        };
        let mut items = vec![item(
            "bulk-move-starred".into(),
            "Starred".into(),
            BulkTarget::Starred,
        )];
        for (id, title) in bulk_sections(&self.view.sections) {
            let key = format!("bulk-move-{id}");
            items.push(item(key, title, BulkTarget::Section(id)));
        }
        items.push(item(
            "bulk-move-home".into(),
            "Remove from section".into(),
            BulkTarget::Home,
        ));
        items.push(Item::separator());
        items.push(Item::new("bulk-move-new", "Create section").on(|s, tx| {
            let channels = s.bulk_checked();
            s.close_bulk_manage();
            s.ask_new_section(channels, tx);
        }));
        let anchor = Anchor::Element {
            key: MOVE_KEY.into(),
            placement: Placement::TopEnd,
            gap: 4.0,
        };
        self.open_menu(Menu::new("bulk-move-menu", anchor, items));
    }
}

/// The dialog and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme, window_h: f32) -> Option<El> {
    let b = s.bulk.as_ref()?;
    let title = row()
        .w_full()
        .center_y()
        .child(
            text("Bulk manage conversations")
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong)
                .truncate(),
        )
        .child(spacer())
        .child(modal::glyph_button(
            "bulk-close",
            "Close",
            &icons::CLOSE_16,
            t,
            |s| s.close_bulk_manage(),
        ));
    let field = text_input(&b.query, TextStyle::new(FONT, 400.0))
        .key(FIND_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Find a conversation", t.text_tertiary)
        .no_focus_ring()
        .label("Find a conversation")
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.bulk.as_mut().map(|b| &mut b.query)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            if ev.key == Key::Escape && ev.mods == Mods::NONE {
                s.close_bulk_manage();
                return true;
            }
            false
        });
    let field = list_counts::counted(field, |_, tx| tx.scroll_to_y(LIST_KEY, 0.0));
    let search = modal::search_field(field, t);

    let entries: Rc<[BulkEntry]> = bulk_entries(&s.view.sections, &b.query.text).into();
    let (list_id, list) = if entries.is_empty() {
        ("empty", empty_state(&b.query.text, t))
    } else {
        ("rows", rows(entries, t))
    };
    let list = col()
        .key(LIST_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(
            fade_through(
                list_id,
                col().w_full().px(MODAL_PAD_X - ROW_INSET).child(list),
            )
            .w_full(),
        );

    let count = s.bulk_checked().len();
    let can_move = count > 0 && s.view.sections_editable;
    let footer = row()
        .w_full()
        .px(MODAL_PAD_X)
        .py(z(12.0))
        .gap(MODAL_BUTTON_GAP)
        .center_y()
        .child(
            text(selected_label(count))
                .key("bulk-count")
                .font(TextStyle::new(META_FONT, 400.0))
                .color(t.text_secondary),
        )
        .child(spacer())
        .child(modal::button(
            "bulk-cancel",
            "Cancel",
            Kind::Outline,
            modal::MEDIUM,
            t,
            |s: &mut State, _: &mut Tx| s.close_bulk_manage(),
        ))
        .child(modal::button_opt(
            MOVE_KEY,
            "Move to\u{2026}",
            Kind::Primary,
            modal::MEDIUM,
            t,
            can_move.then_some(|s: &mut State, _: &mut Tx| s.open_bulk_move_menu()),
        ));
    let surface = col()
        .key("bulk-manage")
        .role("dialog")
        .label("Bulk manage conversations")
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
                .child(search),
        )
        .child(el().w_full().h(HAIRLINE).fill(t.divider))
        .child(list)
        .child(el().w_full().h(HAIRLINE).fill(t.divider))
        .child(footer);
    Some(modal::layer(
        "bulk-manage-scrim",
        None,
        true,
        t,
        surface,
        |s| s.close_bulk_manage(),
    ))
}

/// The rows of `entries`, built only as they come into view.
fn rows(entries: Rc<[BulkEntry]>, t: &Theme) -> El {
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let keys = entries.clone();
    col()
        .key("bulk-rows")
        .role("group")
        .label("Conversations")
        // One Tab stop: Up and Down move over the check boxes, Space toggles.
        .focus_group()
        .focus_group_axis(FocusGroupAxis::Vertical)
        .focus_group_memory(true)
        .w_full()
        .growth(growth)
        .no_scroll_anchor()
        .virtual_rows(
            entries.len(),
            ROW_H,
            move |s: &State, i| match keys.get(i).and_then(|e| at(s, *e)) {
                Some((r, _)) => Cow::Owned(format!("bulk-row-{}", r.id)),
                None => Cow::Borrowed(""),
            },
            move |s: &State, i| match entries.get(i).and_then(|e| at(s, *e)) {
                Some((r, section)) => line(s, r, section, &t),
                None => el(),
            },
        )
}

/// The row of `e` and its section's name.
fn at(s: &State, e: BulkEntry) -> Option<(&ChannelRow, &str)> {
    let section = s.view.sections.get(e.section)?;
    let home = s.view.sections.get(e.home)?;
    Some((section.rows.get(e.row)?, home.title.as_str()))
}

fn line(s: &State, r: &ChannelRow, section: &str, t: &Theme) -> El {
    let on = s.bulk.as_ref().is_some_and(|b| b.checked.contains(&r.id));
    let glyph = match r.kind {
        ChannelKind::Channel => text("#")
            .font(TextStyle::new(FONT, 400.0))
            .color(t.text_secondary),
        ChannelKind::PrivateChannel => icon(&icons::LOCK_14, 14.0).color(t.text_secondary),
        ChannelKind::Im | ChannelKind::Mpim => avatar::tile(
            s,
            r.avatar.as_ref(),
            r.tile_label(),
            GLYPH,
            z(3.0),
            z(9.0),
            (t.badge_text, t.badge_bg),
        ),
    };
    let id = r.id.clone();
    let line = row()
        .key(format!("bulk-row-{}", r.id))
        .role("checkbox")
        .label(format!("{}, {section}", r.name))
        .checked(on)
        .w_full()
        .h(ROW_H)
        .px(ROW_INSET)
        .gap(z(10.0))
        .radius(MODAL_BUTTON_RADIUS)
        .center_y()
        .child(checkbox::checkbox(on, BOX, t))
        .child(
            row()
                .w(GLYPH)
                .min_w(GLYPH)
                .center()
                .a11y_hidden()
                .child(glyph),
        )
        .child(
            text(r.name.clone())
                .font(TextStyle::new(FONT, 400.0))
                .color(t.text_strong)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(section.to_string())
                .a11y_hidden()
                .font(TextStyle::new(META_FONT, 400.0))
                .color(t.text_tertiary)
                .truncate()
                .max_w(SECTION_MAX_W),
        );
    clickable(
        line,
        t.hover_pane,
        Some(move |s: &mut State, tx: &mut Tx| s.bulk_toggle(&id, tx)),
    )
}

fn empty_state(query: &str, t: &Theme) -> El {
    let words = if query.trim().is_empty() {
        "No conversations".to_string()
    } else {
        format!("No conversations match \u{201c}{}\u{201d}", query.trim())
    };
    empty::block("bulk-empty")
        .grow(0.0)
        .h(ROW_H * 3.0)
        .child(empty::line(
            words,
            TextStyle::new(FONT, 400.0),
            t.text_tertiary,
        ))
}
