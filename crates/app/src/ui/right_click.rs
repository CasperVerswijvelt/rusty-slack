//! A right-click on a message: its menu, or a link's, with "Copy" first while some of its text is
//! selected. On macOS a word outside the selection is selected, as the text's own Copy menu does
//! there (the row's handler replaces that menu). Windows and Linux select nothing: a selection
//! elsewhere stays, and "Copy" copies it only if it is in the clicked message.

use super::{Pane, State, menu::Anchor};
use rune::Tx;
use slack_core::CopyImage;
use std::{cell::RefCell, ops::Range, rc::Rc};

/// The words of a selectable text of a message, for picking one of them.
pub(super) struct Words(pub String);

/// On a picture of a message: what "Copy image" takes of it.
pub(super) struct ClickedPicture(pub CopyImage);

/// Key of the row of message `ts`: a selection under it is the message's.
pub(super) fn line_key(pane: Pane, ts: &str) -> String {
    format!("{}line-{ts}", pane.prefix())
}

/// The selection, when some of it is in the row of message `ts`.
pub(super) fn selected(tx: &Tx, pane: Pane, ts: &str) -> Option<String> {
    let selection = tx.text_selection()?;
    let row = format!("/{}/", line_key(pane, ts));
    let mut texts = selection.texts().iter();
    texts
        .any(|t| t.is_selected() && t.path().contains(&row))
        .then(|| selection.text().to_string())
}

fn picture_of(picked: Option<&rune::Picked>) -> Option<CopyImage> {
    Some(picked?.data::<ClickedPicture>()?.0.clone())
}

impl State {
    /// A right-click at window point `(x, y)` on the row of message `ts`.
    pub(super) fn right_click_message(
        &mut self,
        pane: Pane,
        ts: &str,
        (x, y): (f32, f32),
        tx: &mut Tx,
    ) {
        let copy = selected(tx, pane, ts);
        let row = line_key(pane, ts);
        let ts = ts.to_string();
        if !self.right_click_picks_word {
            return tx.element_at_in(row, x, y, move |s: &mut State, picked, _| {
                let picture = picture_of(picked.as_ref());
                s.open_message_menu_on(pane, &ts, Anchor::Point(x, y), copy, picture);
            });
        }
        let marked: Vec<(String, Range<usize>)> = tx
            .text_selection()
            .into_iter()
            .flat_map(|s| s.texts())
            .map(|t| (t.path().to_string(), t.range()))
            .collect();
        // Both queries go out from the press itself: a query made inside another's callback
        // runs where Rune drops its `select_text`.
        let under = Rc::new(RefCell::new(None));
        let found = under.clone();
        let picture = Rc::new(RefCell::new(None));
        let pictured = picture.clone();
        tx.element_at_in(row.clone(), x, y, move |_: &mut State, picked, _| {
            *pictured.borrow_mut() = picture_of(picked.as_ref());
            *found.borrow_mut() =
                picked.and_then(|p| Some((p.path().to_string(), p.data::<Words>()?.0.clone())));
        });
        tx.text_at_in(row, x, y, false, move |s: &mut State, hit, tx| {
            let word = under.borrow_mut().take().and_then(|(path, words)| {
                let at = hit.filter(|h| h.path() == path)?.offset();
                // Past a line's end there is no word to pick, though the text's box goes on.
                let rest = words.get(at..)?;
                if rest.is_empty() || rest.starts_with('\n') {
                    return None;
                }
                let selected = marked
                    .iter()
                    .any(|(p, r)| *p == path && !r.is_empty() && (r.start..=r.end).contains(&at));
                let word = slack_core::word_at(&words, at);
                (!selected && !word.is_empty()).then(|| (path, words[word.clone()].into(), word))
            });
            let Some((path, picked, range)) = word else {
                let picture = picture.borrow_mut().take();
                return s.open_message_menu_on(pane, &ts, Anchor::Point(x, y), copy, picture);
            };
            tx.select_text(path, range);
            // The menu is modal, and Rune selects nothing outside an open one: it opens a frame
            // later, once the word is selected.
            tx.elements_at(x, y, move |s: &mut State, _, _| {
                s.open_message_menu(pane, &ts, Anchor::Point(x, y), Some(picked));
            });
        });
    }
}
