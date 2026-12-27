//! A very long paste goes into the box as any other, and a line above the box offers to send
//! it as a text snippet. The limit and finding the pasted part again are `slack-core`'s.

use super::{
    Pane, State, edit_flow::Return, format_strip::Field, modal, rich_input::pasted_link,
    switcher::fade_through_slot, theme::*,
};
use rune::{ClipboardContent, El, InputCause, Key, KeyEvent, LiveRegion, Mods, Tx, col, row, text};
use slack_core::{LONG_PASTE_OFFER, ViewState, find_part, inserted_range, is_long_paste};

/// A long paste in box `key` that the field has not put in yet.
struct Pending {
    key: String,
    selection: (usize, usize),
    before: usize,
    pasted: String,
}

/// The pasted part of box `key`.
#[derive(Clone)]
pub(super) struct Pasted {
    pub(super) key: String,
    /// The clipboard's text, what the snippet takes.
    pub(super) text: String,
    /// What the box holds of it, from byte `at`.
    pub(super) boxed: String,
    pub(super) at: usize,
}

#[derive(Default)]
pub(super) struct LongPaste {
    pending: Option<Pending>,
    offer: Option<Pasted>,
}

impl LongPaste {
    pub(super) fn clear(&mut self) {
        *self = LongPaste::default();
    }
}

impl State {
    /// A paste into the message box of `pane`: files and images attach, text goes in as
    /// [`State::paste_rich`] says, and a long one is noted. New message takes no snippets, so it gets no offer.
    pub(super) fn box_paste(
        &mut self,
        pane: Pane,
        field: &Field,
        c: &ClipboardContent,
        tx: &mut Tx,
    ) -> bool {
        if self.paste_files(pane, c) {
            return true;
        }
        if let Field::Composer(key) = field
            && is_long_paste(c.text())
            && self.snippet_key(pane).as_ref() == Some(key)
            && let Some(edit) = self.composers.get(key)
            // An address over a selection links the words there: nothing is put in.
            && (edit.selected().is_empty() || pasted_link(c).is_none())
        {
            self.long_paste.pending = Some(Pending {
                key: key.clone(),
                selection: edit.range(),
                before: edit.text.len(),
                pasted: c.text().to_string(),
            });
        }
        let taken = self.paste_rich(field, c);
        if taken {
            self.long_paste_in(tx);
        }
        taken
    }

    /// The box was edited: a noted paste that is now in gets its offer, and an offer whose
    /// pasted part is gone or changed is dropped.
    pub(super) fn long_paste_edited(&mut self, field: &Field, tx: &mut Tx) {
        if tx.input_cause() == Some(InputCause::Paste) {
            self.long_paste_in(tx);
        }
        let Field::Composer(key) = field else {
            return;
        };
        let gone = self.long_paste.offer.as_ref().is_some_and(|o| {
            &o.key == key
                && (self.composers.get(key))
                    .is_none_or(|e| find_part(&e.text, &o.boxed, o.at).is_none())
        });
        if gone {
            self.long_paste.offer = None;
        }
    }

    fn long_paste_in(&mut self, tx: &mut Tx) {
        let Some(p) = self.long_paste.pending.take() else {
            return;
        };
        let Some(edit) = self.composers.get(&p.key) else {
            return;
        };
        let Some(range) = inserted_range(p.selection, p.before, &edit.text, &p.pasted) else {
            return;
        };
        let at = range.start;
        let boxed = edit.text[range].to_string();
        self.long_paste.offer = Some(Pasted {
            key: p.key,
            text: p.pasted,
            boxed,
            at,
        });
        tx.announce(LONG_PASTE_OFFER.to_string(), LiveRegion::Polite);
    }

    /// Another conversation or thread is shown: the offer goes.
    pub(super) fn long_paste_left(&mut self, before: &ViewState) {
        let root = |v: &ViewState| v.thread.as_ref().map(|t| t.root_ts.clone());
        if before.selected != self.view.selected || root(before) != root(&self.view) {
            self.long_paste.clear();
        }
    }

    /// Takes the pasted part out of its box, when it still stands there unchanged.
    pub(super) fn remove_pasted(&mut self, p: &Pasted) {
        if self
            .long_paste
            .offer
            .as_ref()
            .is_some_and(|o| o.key == p.key)
        {
            self.long_paste.offer = None;
        }
        let Some(edit) = self.composers.get_mut(&p.key) else {
            return;
        };
        let Some(range) = find_part(&edit.text, &p.boxed, p.at) else {
            return;
        };
        edit.set_selection(range.start, range.end);
        edit.insert("");
        self.draft_edited(&p.key);
    }

    fn dismiss_long_paste(&mut self, pane: Pane) {
        self.long_paste.offer = None;
        self.restore_focus(Return::Composer(pane));
    }
}

/// The offer above the box of `pane`, which grows from nothing and back.
pub(super) fn slot(s: &State, t: &Theme, pane: Pane) -> El {
    let offer = s.long_paste.offer.as_ref().filter(|o| {
        s.snippet_key(pane).as_ref() == Some(&o.key)
            && s.composers.get(&o.key).is_some_and(|e| !e.text.is_empty())
    });
    let shown = offer.map(|o| {
        let key = format!("{}long-paste", pane.prefix());
        (key.clone(), col().w_full().child(line(o, &key, pane, t)))
    });
    fade_through_slot(shown).w_full()
}

fn line(o: &Pasted, key: &str, pane: Pane, t: &Theme) -> El {
    let pasted = o.clone();
    let create = modal::button(
        &format!("{key}-create"),
        "Create snippet",
        modal::Kind::Outline,
        modal::SMALL,
        t,
        move |s: &mut State, tx: &mut Tx| s.open_pasted_snippet(pane, pasted.clone(), tx),
    );
    let keep = modal::button(
        &format!("{key}-keep"),
        "Keep as text",
        modal::Kind::Outline,
        modal::SMALL,
        t,
        move |s: &mut State, _: &mut Tx| s.dismiss_long_paste(pane),
    );
    row()
        .key(key.to_string())
        .w_full()
        .flex_wrap()
        .px(COMPOSER_INSET)
        .py(z(4.0))
        .gap(z(8.0))
        .center_y()
        .role("group")
        .label(LONG_PASTE_OFFER)
        .on_key_preview(move |s: &mut State, ev: &KeyEvent, _: &mut Tx| {
            let esc = ev.key == Key::Escape && ev.mods == Mods::NONE;
            if esc {
                s.dismiss_long_paste(pane);
            }
            esc
        })
        .child(
            text(LONG_PASTE_OFFER)
                .font(rune::TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary)
                .a11y_hidden(),
        )
        .child(create)
        .child(keep)
}
