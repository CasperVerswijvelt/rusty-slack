//! What the Preferences pages with a list of picks share (VIP, channels left out of search):
//! the search field with its matches, and the rows with "Remove".

use super::{FONT, Prefs, notifications::note, rows::input_box};
use crate::ui::{
    State, icons, list_counts, modal,
    motion::Motion,
    pick_list,
    switcher::{fade_through_slot, listed},
    theme::*,
};
use rune::{
    El, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, col, edit_access_opt, icon, row, spacer,
    text, text_input,
};

const ROW_H: f32 = 44.0;

/// A field's text and highlighted match.
#[derive(Default)]
pub(super) struct Pick {
    query: TextEdit,
    at: usize,
}

impl Pick {
    pub(super) fn text(&self) -> &str {
        &self.query.text
    }
}

/// One such field and its list. `name` starts their keys.
pub(super) struct Adder {
    pub(super) name: &'static str,
    /// The field's name for a screen reader.
    pub(super) label: &'static str,
    pub(super) placeholder: &'static str,
    /// What the matches are.
    pub(super) matches_label: &'static str,
    pub(super) get: fn(&Prefs) -> &Pick,
    pub(super) get_mut: fn(&mut Prefs) -> &mut Pick,
    /// The ids offered for the typed text, in order.
    pub(super) offered: fn(&State) -> Vec<String>,
    /// Whether what is offered answers what the field says.
    pub(super) answered: fn(&State) -> bool,
    pub(super) add: fn(&mut State, String, &mut Tx),
    /// The field's text changed.
    pub(super) typed: fn(&mut State),
}

impl Adder {
    fn key(&self, part: &str) -> String {
        format!("{}-{part}", self.name)
    }

    fn match_key(&self, id: &str) -> String {
        format!("{}-match-{id}", self.name)
    }

    fn remove_key(&self, id: &str) -> String {
        format!("{}-remove-{id}", self.name)
    }

    fn pick<'a>(&self, s: &'a State) -> Option<&'a Pick> {
        s.prefs.as_ref().map(self.get)
    }
}

impl State {
    /// Empties the field, when its page or Preferences goes.
    pub(super) fn clear_pick(&mut self, a: &'static Adder) {
        let Some(p) = &mut self.prefs else { return };
        let pick = (a.get_mut)(p);
        if pick.query.text.is_empty() {
            return;
        }
        pick.query.clear();
        self.pick_typed(a);
    }

    fn pick_typed(&mut self, a: &'static Adder) {
        let Some(p) = &mut self.prefs else { return };
        (a.get_mut)(p).at = 0;
        (a.typed)(self);
    }

    /// The list under the field while it has the keys, for its count.
    pub(super) fn pick_listed(&self, a: &'static Adder) -> Option<(usize, bool)> {
        let q = &a.pick(self)?.query;
        (q.focused && !q.text.trim().is_empty())
            .then(|| ((a.offered)(self).len(), !(a.answered)(self)))
    }

    fn pick_move(&mut self, a: &'static Adder, down: bool, tx: &mut Tx) -> bool {
        let offered = (a.offered)(self);
        let n = offered.len();
        let Some(p) = &mut self.prefs else {
            return false;
        };
        if n == 0 {
            return false;
        }
        let pick = (a.get_mut)(p);
        let at = pick.at.min(n - 1);
        pick.at = if down {
            (at + 1).min(n - 1)
        } else {
            at.saturating_sub(1)
        };
        tx.scroll_into_view(a.match_key(&offered[pick.at]));
        true
    }

    /// Enter: adds the highlighted match, once the matches are those of the typed text.
    fn pick_enter(&mut self, a: &'static Adder, tx: &mut Tx) {
        let at = a.pick(self).map_or(0, |p| p.at);
        let mut offered = (a.offered)(self);
        if !offered.is_empty() && (a.answered)(self) {
            let id = offered.swap_remove(at.min(offered.len() - 1));
            self.pick_add(a, id, tx);
        }
    }

    fn pick_add(&mut self, a: &'static Adder, id: String, tx: &mut Tx) {
        (a.add)(self, id, tx);
        self.clear_pick(a);
    }
}

/// Call before `id` is removed: from the keyboard the focus goes on to the next row's
/// "Remove", else to the field, where the page has one.
pub(super) fn focus_after_remove<'a>(
    a: &Adder,
    ids: impl Iterator<Item = &'a str>,
    id: &str,
    tx: &mut Tx,
) {
    if !tx.focus_visible() {
        return;
    }
    match ids.skip_while(|i| *i != id).nth(1) {
        Some(next) => tx.focus(a.remove_key(next), true),
        None => tx.focus_when_shown(a.key("search"), true),
    }
}

/// The field.
pub(super) fn field(a: &'static Adder, p: &Prefs, t: &Theme) -> El {
    let get_mut = a.get_mut;
    let field = text_input(&(a.get)(p).query, TextStyle::new(FONT + 1.0, 400.0))
        .key(a.key("search"))
        .grow(1.0)
        .min_w(0.0)
        .single_line()
        // A 24 pt target.
        .py(4.0)
        .color(t.text_body)
        .placeholder(a.placeholder, t.text_tertiary)
        .no_focus_ring()
        .label(a.label)
        .on_edit_opt(edit_access_opt(move |s: &mut State| {
            s.prefs.as_mut().map(|p| &mut get_mut(p).query)
        }))
        .on_key_preview(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            if ev.mods != Mods::NONE {
                return false;
            }
            match ev.key {
                Key::Down => s.pick_move(a, true, tx),
                Key::Up => s.pick_move(a, false, tx),
                // Empties the field first.
                Key::Escape => {
                    if a.pick(s).is_some_and(|p| p.query.text.is_empty()) {
                        s.close_prefs();
                    } else {
                        s.clear_pick(a);
                    }
                    true
                }
                _ => false,
            }
        })
        .on_submit(move |s: &mut State, tx: &mut Tx| s.pick_enter(a, tx));
    let field = list_counts::counted(field, move |s, _| s.pick_typed(a));
    input_box(false, t)
        .w_full()
        .gap(8.0)
        .child(icon(&icons::SEARCH, 15.0).color(t.text_tertiary))
        .child(field)
}

/// Under the field: the matches, each an id, its name and what it shows; `no_match` when the
/// typed text has none.
pub(super) fn matches(
    a: &'static Adder,
    s: &State,
    p: &Prefs,
    found: Vec<(String, String, Vec<El>)>,
    no_match: impl FnOnce(&str) -> String,
    t: &Theme,
) -> El {
    let pick = (a.get)(p);
    let typed = pick.query.text.trim();
    let slot = if !found.is_empty() {
        let at = pick.at.min(found.len() - 1);
        let rows = found
            .into_iter()
            .enumerate()
            .map(|(i, (id, name, content))| {
                let line = pick_list::row_line(a.match_key(&id))
                    .label(name)
                    .children(content);
                let add = move |s: &mut State, tx: &mut Tx| s.pick_add(a, id.clone(), tx);
                pick_list::option(line, i == at, pick.query.focused, Some(add), t)
            });
        let list = col()
            .role("listbox")
            .label(a.matches_label)
            .w_full()
            .padding(MENU_PAD)
            .radius(SEARCH_DROPDOWN_RADIUS)
            .border(1.0, t.border_strong)
            .children(rows);
        Some((a.key("matches"), list))
    } else if !typed.is_empty() && (a.answered)(s) {
        let line = note(&no_match(typed), t).w_full();
        Some((a.key("no-match"), line))
    } else {
        None
    };
    fade_through_slot(slot).w_full()
}

/// The "Remove" button of a row.
pub(super) fn remove_button(
    a: &Adder,
    id: &str,
    name: &str,
    remove: impl Fn(&mut State, &mut Tx) + 'static,
    t: &Theme,
) -> El {
    let key = a.remove_key(id);
    modal::button(
        &key,
        "Remove",
        modal::Kind::Outline,
        modal::SMALL,
        t,
        remove,
    )
    .label(format!("Remove {name}"))
}

/// One row of the list: what it shows, then its button.
pub(super) fn line(a: &Adder, id: &str, content: Vec<El>, remove: Option<El>) -> El {
    let line = row()
        .w_full()
        .h(ROW_H)
        .px(8.0)
        .gap(10.0)
        .center_y()
        .children(content)
        .child(spacer())
        .children(remove);
    listed(format!("{}-row-{id}", a.name), line)
}

/// The list of `name`, and `empty` said while it has no rows.
pub(super) fn list(name: &str, rows: Vec<El>, empty: &str, t: &Theme) -> [El; 2] {
    let none = rows
        .is_empty()
        .then(|| (format!("{name}-empty"), note(empty, t)));
    let list = col()
        .key(format!("{name}-list"))
        .w_full()
        .mount_whole()
        .frame_motion(Motion::size(Motion::MEDIUM))
        .children(rows);
    [list, fade_through_slot(none).w_full()]
}

/// A row's name.
pub(super) fn name(label: &str, t: &Theme) -> El {
    text(label.to_string())
        .font(TextStyle::new(FONT + 1.0, 700.0))
        .color(t.text_strong)
        .truncate()
        .min_w(0.0)
        .shrink()
}
