//! "Find in section": a small dialog over one sidebar section's conversations, those the section
//! keeps out of sight included. What matches is `slack_core::find_in_section`'s.

use super::edit_flow::Return;
use super::{
    State, empty, icons, list_counts, modal,
    pick_list::{self, ROW_H},
    theme::*,
};
use rune::{
    El, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Spring, TextEdit, TextStyle, Tx, col,
    edit_access_opt, row, spacer, text, text_input,
};
use slack_core::{ChannelKind, ChannelRow, JumpKind, find_in_section};
use std::borrow::Cow;
use std::rc::Rc;

const FIELD_KEY: &str = "section-find-field";
const LIST_KEY: &str = "section-find-list";
const W: f32 = 420.0;
const LIST_H: f32 = 320.0;
const MARK: f32 = z(18.0);

/// The open dialog.
pub(super) struct SectionFind {
    pub(super) section: String,
    query: TextEdit,
    selected: usize,
    /// The field that had the focus: it gets it back on close.
    from: Return,
    /// Opened by keys: the section's header gets the focus back instead.
    by_keys: bool,
}

impl State {
    pub(super) fn open_section_find(&mut self, section: &str, tx: &mut Tx) {
        let by_keys = tx.by_keys();
        let Some(from) = self.begin_modal() else {
            return;
        };
        self.section_find = Some(SectionFind {
            section: section.to_string(),
            query: TextEdit::default(),
            selected: 0,
            from,
            by_keys,
        });
        tx.focus(FIELD_KEY, true);
    }

    fn dismiss_section_find(&mut self) {
        if let Some(f) = self.section_find.take() {
            self.restore_focus(f.from);
        }
    }

    /// Esc: back to where the keys were.
    fn close_section_find(&mut self, tx: &mut Tx) {
        match &self.section_find {
            Some(f) if f.by_keys => {
                tx.focus(format!("section-header-{}", f.section), true);
                self.section_find = None;
            }
            _ => self.dismiss_section_find(),
        }
    }

    fn section_found(&self) -> Vec<&ChannelRow> {
        self.section_find.as_ref().map_or_else(Vec::new, |f| {
            find_in_section(&self.view.sections, &f.section, &f.query.text).collect()
        })
    }

    /// The rows of the find field's list, while it has the keys.
    pub(super) fn section_find_listed(&self) -> Option<(usize, bool)> {
        self.section_find.as_ref().filter(|f| f.query.focused)?;
        Some((self.section_found().len(), false))
    }

    fn section_find_move(&mut self, down: bool, tx: &mut Tx) {
        let last = self.section_found().len().saturating_sub(1);
        let Some(f) = &mut self.section_find else {
            return;
        };
        f.selected = match down {
            true => (f.selected + 1).min(last),
            false => f.selected.saturating_sub(1),
        };
        let at = f.selected;
        if let Some(r) = self.section_found().get(at) {
            tx.scroll_into_view(row_key(&r.id));
        }
    }

    fn section_find_open(&mut self, id: &str) {
        if let Some(f) = self.section_find.take() {
            self.restore_focus(f.from);
            self.sidebar_open(id);
        }
    }

    fn section_find_enter(&mut self) {
        let at = self.section_find.as_ref().map_or(0, |f| f.selected);
        if let Some(id) = self.section_found().get(at).map(|r| r.id.clone()) {
            self.section_find_open(&id);
        }
    }
}

fn row_key(id: &str) -> String {
    format!("section-find-row-{id}")
}

fn kind(r: &ChannelRow) -> JumpKind {
    match r.kind {
        ChannelKind::Channel => JumpKind::Channel,
        ChannelKind::PrivateChannel => JumpKind::PrivateChannel,
        ChannelKind::Im => JumpKind::Dm,
        ChannelKind::Mpim => JumpKind::GroupDm,
    }
}

/// The dialog and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let f = s.section_find.as_ref()?;
    let sec = s.view.sections.iter().find(|sec| sec.id == f.section)?;
    let name = format!("Find in {}", sec.title);
    let title = row()
        .w_full()
        .center_y()
        .gap(z(8.0))
        .child(
            text(name.clone())
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong)
                .truncate()
                .min_w(0.0)
                .shrink(),
        )
        .child(spacer())
        .child(modal::glyph_button(
            "section-find-close",
            "Close",
            &icons::CLOSE_16,
            t,
            State::dismiss_section_find,
        ));
    let field = text_input(&f.query, TextStyle::new(MODAL_FIELD_FONT, 400.0))
        .key(FIELD_KEY)
        .grow(1.0)
        .color(t.text_body)
        .placeholder("Find a conversation", t.text_tertiary)
        .no_focus_ring()
        .label(name.clone())
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.section_find.as_mut().map(|f| &mut f.query)
        }))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            match ev.key {
                Key::Down | Key::Up => s.section_find_move(ev.key == Key::Down, tx),
                Key::Escape => s.close_section_find(tx),
                _ => return false,
            }
            true
        })
        .on_submit(|s: &mut State, _: &mut Tx| s.section_find_enter());
    let field = list_counts::counted(field, |s, tx| {
        if let Some(f) = &mut s.section_find {
            f.selected = 0;
        }
        tx.scroll_to_y(LIST_KEY, 0.0);
    });
    let rows: Rc<[ChannelRow]> = s.section_found().into_iter().cloned().collect();
    let list = col()
        .key(LIST_KEY)
        .w_full()
        .h(LIST_H)
        .shrink()
        .min_h(0.0)
        .px(z(8.0))
        .py(z(8.0))
        .scroll(ScrollSpec::default())
        .child(match rows.is_empty() {
            true => empty::message("section-find-empty", "No matches", t),
            false => list_of(rows, t),
        });
    let surface = col()
        .key("section-find")
        .role("dialog")
        .label(name)
        .w(W)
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
                .child(modal::search_field(field, t)),
        )
        .child(rune::el().w_full().h(HAIRLINE).fill(t.divider))
        .child(list);
    Some(modal::layer(
        "section-find-scrim",
        None,
        true,
        t,
        surface,
        State::dismiss_section_find,
    ))
}

/// The rows, built only as they come into view.
fn list_of(rows: Rc<[ChannelRow]>, t: &Theme) -> El {
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let keys = rows.clone();
    col()
        .key("section-find-rows")
        .role("listbox")
        .label("Conversations")
        .w_full()
        .growth(growth)
        .no_scroll_anchor()
        .virtual_rows(
            rows.len(),
            ROW_H,
            move |_: &State, i| {
                (keys.get(i)).map_or(Cow::Borrowed(""), |r| Cow::Owned(row_key(&r.id)))
            },
            move |s: &State, i| match rows.get(i) {
                Some(r) => line(s, r, i, &t),
                None => rune::el(),
            },
        )
}

fn line(s: &State, r: &ChannelRow, i: usize, t: &Theme) -> El {
    let f = s.section_find.as_ref();
    let current = f.is_some_and(|f| f.selected == i);
    let focused = f.is_some_and(|f| f.query.focused);
    let line = pick_list::row_line(row_key(&r.id))
        .label(r.name.clone())
        .child(pick_list::mark(
            s,
            kind(r),
            r.avatar.as_ref(),
            &r.tile_label(),
            ("section-find", &r.id),
            MARK,
            t,
        ))
        .child(
            text(r.name.clone())
                .font(TextStyle::new(pick_list::TEXT_SIZE, 400.0))
                .color(t.text_strong)
                .truncate()
                .min_w(0.0)
                .shrink(),
        );
    let id = r.id.clone();
    let open = move |s: &mut State| s.section_find_open(&id);
    pick_list::option(line, current, focused, Some(open), t)
}
