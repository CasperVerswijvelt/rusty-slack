//! "Save as draft" in the box's "+" menu, the button over a box with saved drafts and its menu,
//! and the swap of the box's text with one. The box is found by its composer's key.

use super::richtext_edit::{doc_from_edit, edit_from_doc};
use super::{
    Pane, State,
    announce::say,
    clickable::clickable,
    icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    theme::*,
};
use rune::{El, HasPopup, TextStyle, col, row, text};
use rune_kit::Placement;
use slack_core::{
    Command, DRAFT_OPENED, DRAFT_SAVED, Doc, DraftsCommand, NEW_MESSAGE_KEY, SavedDraftCommand,
    Span, ViewState,
};

const MENU_KEY: &str = "saved-drafts-menu";

const MENU_W: f32 = 320.0;

/// The key of the button over the box of `pane`.
fn button_key(pane: Pane) -> String {
    format!("{}composer-saved-drafts", pane.prefix())
}

impl State {
    /// The "+" menu's items for saved drafts: none for the New message pane, which keeps none.
    pub(super) fn save_draft_items(&mut self, pane: Pane, key: Option<String>) -> Vec<Item> {
        let Some(key) = key.filter(|k| k != NEW_MESSAGE_KEY) else {
            return Vec::new();
        };
        let view = self.view.clone();
        let text = !doc_from_edit(self.composer_with(&key, &view)).is_empty();
        let save = Item::new("save-draft", "Save as draft")
            .icon(&icons::PENCIL)
            .on_if(text, move |s, tx| {
                s.swap_draft(&key, None);
                say(DRAFT_SAVED, tx);
                s.focus_composer(pane);
            });
        vec![Item::separator(), save]
    }

    /// Puts the text of box `key` among its saved drafts, and with `open` that one into the
    /// box, caret at its end (false when there was nothing to do). The core is told in the same press; a refusal comes back as a
    /// revert ([`State::apply_reverts`]).
    pub(super) fn swap_draft(&mut self, key: &str, open: Option<i64>) -> bool {
        // A stale view still lists what is on its way into the box.
        if open.is_some_and(|id| self.opening_saved(id)) {
            return false;
        }
        let view = self.view.clone();
        let new = match open {
            Some(id) => {
                let of = view.saved_drafts.get(key);
                let Some(d) = of.and_then(|b| b.items.iter().find(|d| d.id == id)) else {
                    return false;
                };
                Doc::from_draft(&d.text)
            }
            None => Doc::default(),
        };
        let old = doc_from_edit(self.composer_with(key, &view));
        if open.is_none() && old.is_empty() {
            return false;
        }
        self.opening.extend(open.map(|id| (key.to_string(), id)));
        self.set_box(key, &new, &view);
        let text = match old.is_empty() {
            true => String::new(),
            false => old.to_draft(),
        };
        self.drafts.edited(key);
        self.command(Command::Drafts(DraftsCommand::Saved(
            SavedDraftCommand::Swap {
                key: key.into(),
                text,
                open,
            },
        )));
        self.check_members(key);
        true
    }

    /// Saved draft `id` was picked and the view still lists it.
    pub(super) fn opening_saved(&self, id: i64) -> bool {
        self.opening.iter().any(|(_, of)| *of == id)
    }

    /// Box `key` holds `doc`, the caret at its end.
    fn set_box(&mut self, key: &str, doc: &Doc, view: &ViewState) {
        let e = self.composer_with(key, view);
        let focused = e.focused;
        *e = edit_from_doc(doc, &view.pill_names);
        e.set_caret(e.text.len());
        e.focused = focused;
    }

    /// Gives each box whose swap the disk refused its text back, once per `seq`: in place of
    /// what the swap put there, or before what was typed since.
    pub(super) fn apply_reverts(&mut self, view: &ViewState) {
        for r in view.draft_reverts.iter() {
            if r.seq <= self.reverted {
                continue;
            }
            self.reverted = r.seq;
            // A send waiting for this box would send something else.
            self.drafts.edited(&r.key);
            self.opening.retain(|(key, _)| *key != r.key);
            let back = Doc::from_draft(&r.back);
            let held = doc_from_edit(self.composer_with(&r.key, view));
            // As the field holds it: not every stored text comes out of it unchanged.
            let shown = edit_from_doc(&Doc::from_draft(&r.shown), &view.pill_names);
            if held == doc_from_edit(&shown) {
                self.set_box(&r.key, &back, view);
                self.draft_edited(&r.key);
            } else if !back.is_empty() {
                self.merge_back(&r.key, &back, view);
            }
            self.command(Command::Drafts(DraftsCommand::Saved(
                SavedDraftCommand::Reverted {
                    key: r.key.clone(),
                    text: r.back.clone(),
                },
            )));
        }
        // A pick is over once the view lists its draft no more.
        self.opening.retain(|(key, id)| {
            let of = view.saved_drafts.get(key);
            of.is_some_and(|b| b.items.iter().any(|d| d.id == *id))
        });
    }

    /// The button's menu: each saved draft by its first line and time. The box has the focus
    /// under it, so closing the menu gives it back.
    fn open_saved_menu(&mut self, pane: Pane, key: &str) {
        let Some(of) = self.view.saved_drafts.get(key) else {
            return;
        };
        let items = of.items.iter().map(|d| {
            let (key, id) = (key.to_string(), d.id);
            let words = |text: &str| {
                vec![Span::Text {
                    text: text.to_string(),
                    style: Default::default(),
                }]
            };
            // The time under the line: beside it, the line gets half the width.
            Item::new(format!("saved-draft-{id}"), d.line.clone())
                .rich(words(&d.line), Some(words(&d.time)))
                .on(move |s, tx| {
                    if s.swap_draft(&key, Some(id)) {
                        say(DRAFT_OPENED, tx);
                    }
                    s.focus_composer(pane);
                })
        });
        let anchor = Anchor::Element {
            key: button_key(pane),
            placement: Placement::TopStart,
            gap: MENU_GAP,
        };
        let menu = Menu::new(MENU_KEY, anchor, items.collect())
            .named("Saved drafts")
            .width(MENU_W);
        self.focus_composer(pane);
        self.open_menu(menu);
    }
}

/// "2 drafts" over the box of composer `key`, while it has saved drafts. Its slot grows from
/// nothing and back.
pub(super) fn note(s: &State, t: &Theme, pane: Pane, key: &str) -> El {
    let button = s.view_state().saved_drafts.get(key).map(|of| {
        let key = key.to_string();
        let button = row()
            .key(button_key(pane))
            .role("button")
            .label(of.a11y.clone())
            .has_popup(HasPopup::Menu)
            .h(COMPOSER_NOTE_H)
            .px(z(6.0))
            .radius(COMPOSER_BUTTON_RADIUS)
            .center_y()
            .child(
                text(of.label.clone())
                    .font(TextStyle::new(SECONDARY_FONT, 600.0))
                    .color(t.link),
            );
        let button = clickable(
            button,
            t.hover_pane,
            Some(move |s: &mut State| s.open_saved_menu(pane, &key)),
        );
        row().w_full().px(COMPOSER_INSET - z(6.0)).child(button)
    });
    col()
        .key(format!("{}saved-drafts-slot", pane.prefix()))
        .w_full()
        .frame_motion(Motion::size(Motion::MEDIUM))
        .children(button)
}
