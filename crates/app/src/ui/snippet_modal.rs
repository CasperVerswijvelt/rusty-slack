//! "Create a text snippet" (D14 to D17), from the shortcut in a message box or the "+" menu:
//! a title, a type and the content. What is filled in is kept per message box until it is sent
//! or the app quits, so closing loses nothing. The box's own text is copied in and leaves the
//! box only once a snippet that still holds it is sent. The send and its limits are `slack_core`'s.

use super::edit_flow::Return;
use super::{
    Pane, State, WinUi, bounds,
    clickable::{DISABLED, clickable},
    form_modal, icons, keys,
    long_paste::Pasted,
    menu::{Anchor, Item, Menu},
    modal::{self, Kind},
    motion::Motion,
    richtext_edit::{doc_from_edit, empty_edit},
    switcher::fade_through_slot,
    theme::*,
};
use rune::{
    Color, El, HasPopup, Key, KeyEvent, Mods, TextEdit, TextStyle, Tx, auto_grow, col,
    edit_access_opt, icon, row, spacer, text, text_input,
};
use rune_kit::Placement;
use slack_core::shortcuts::BoxAction;
use slack_core::{
    Command, Doc, NEW_MESSAGE_KEY, SNIPPET_TYPES, SnippetCommand, SnippetDraft, SnippetPhase,
    SnippetProblem, SnippetSend, SnippetType, Status, ViewState, snippet_file_name,
    snippet_problem,
};
use std::collections::HashMap;
use std::collections::hash_map::Entry;

pub(super) const LABEL: &str = "Create a text snippet";

const TITLE_KEY: &str = "snippet-title";
const TYPE_KEY: &str = "snippet-type";
const CONTENT_KEY: &str = "snippet-content";
const MENU_KEY: &str = "snippet-type-menu";

const DIALOG_W: f32 = 640.0;
/// The width of a field's focus ring.
const RING: f32 = z(2.0);
const CONTENT_LINES: usize = 12;
const CONTENT_FONT: f32 = z(11.0);
const CONTENT_LINE_H: f32 = z(16.0);

/// The dialog of one workspace.
#[derive(Default)]
pub(super) struct SnippetUi {
    open: Option<Open>,
    /// By composer key ([`slack_core::composer_key`]).
    drafts: HashMap<String, Draft>,
    /// The `seq` of the last ended send handled, by composer key.
    handled: HashMap<String, u64>,
}

struct Open {
    key: String,
    from: Pane,
}

struct Draft {
    title: TextEdit,
    kind: &'static SnippetType,
    content: TextEdit,
    /// The box's document and text when they were copied in.
    taken: Option<(Doc, String)>,
    /// The long paste the content came from, instead of the whole box.
    pasted: Option<Pasted>,
    /// Create was pressed and the core has not answered yet.
    asked: bool,
    error: Option<String>,
}

impl Draft {
    fn new() -> Draft {
        Draft {
            title: TextEdit::new(""),
            kind: &SNIPPET_TYPES[0],
            content: TextEdit::new(""),
            taken: None,
            pasted: None,
            asked: false,
            error: None,
        }
    }

    fn is_blank(&self) -> bool {
        self.title.text.trim().is_empty() && self.content.text.trim().is_empty()
    }

    /// Takes over `other`, filled in for the same box in another window: neither text is lost.
    fn join(&mut self, other: Draft) {
        if self.is_blank() {
            *self = other;
            return;
        }
        // One title fits: its own, else the other's. Another one goes above its text.
        let mut more = vec![self.content.text.clone()];
        if self.title.text.trim().is_empty() {
            self.title = TextEdit::new(other.title.text.clone());
        } else if other.title.text != self.title.text {
            more.push(other.title.text.clone());
        }
        if other.content.text != self.content.text {
            more.push(other.content.text.clone());
        }
        more.retain(|t| !t.trim().is_empty());
        let text = more.join("\n\n");
        if text != self.content.text {
            self.content = TextEdit::new(text);
        }
    }

    /// Puts a long paste in, unless something else was written here.
    fn take_pasted(&mut self, pasted: Pasted) {
        let own = &self.content.text;
        let copied = self.taken.as_ref().is_some_and(|(_, text)| text == own)
            || self.pasted.as_ref().is_some_and(|p| &p.text == own);
        if !(copied || own.trim().is_empty()) {
            return;
        }
        self.content = TextEdit::new(pasted.text.clone());
        self.content.set_caret(self.content.text.len());
        self.taken = None;
        self.pasted = Some(pasted);
    }

    /// Copies the text of `edit`, a message box, in, unless something else was written here.
    fn take(&mut self, edit: &TextEdit) {
        let own = &self.content.text;
        let copied = self.taken.as_ref().is_some_and(|(_, text)| text == own)
            || self.pasted.as_ref().is_some_and(|p| &p.text == own);
        if edit.text.trim().is_empty() || !(copied || own.trim().is_empty()) {
            return;
        }
        self.pasted = None;
        self.taken = Some((doc_from_edit(edit), edit.text.clone()));
        self.content = TextEdit::new(edit.text.clone());
        self.content.set_caret(edit.text.len());
    }
}

impl SnippetUi {
    /// What is filled in moves to the workspace that takes over; what was sent did not go.
    pub(super) fn take_drafts(&mut self, old: &mut SnippetUi) {
        self.drafts = std::mem::take(&mut old.drafts);
        for d in self.drafts.values_mut() {
            d.asked = false;
        }
    }

    /// Takes over what is filled in in `old`, whose window closes. A send of it runs on.
    pub(super) fn keep(&mut self, old: &mut SnippetUi) {
        for (key, draft) in old.drafts.drain() {
            match self.drafts.entry(key) {
                Entry::Occupied(mut own) => own.get_mut().join(draft),
                Entry::Vacant(slot) => _ = slot.insert(draft),
            }
        }
        for (key, seq) in old.handled.drain() {
            let own = self.handled.entry(key).or_default();
            *own = seq.max(*own);
        }
    }

    /// What is filled in for box `key`, unless its dialog is open.
    fn give(&mut self, key: &str) -> Option<Draft> {
        let open = self.open.as_ref().is_some_and(|o| o.key == key);
        (!open).then(|| self.drafts.remove(key)).flatten()
    }

    pub(super) fn is_open(&self) -> bool {
        self.open.is_some()
    }

    fn draft(&self) -> Option<(&str, &Draft)> {
        let key = &self.open.as_ref()?.key;
        Some((key, self.drafts.get(key)?))
    }

    fn draft_mut(&mut self) -> Option<&mut Draft> {
        self.drafts.get_mut(&self.open.as_ref()?.key)
    }
}

/// The shortcut in the message box of `pane`, before the box's own keys.
pub(super) fn shortcut(field: El, pane: Pane) -> El {
    field.chain_on_key_preview(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
        let ours = keys::box_action(ev, tx) == Some(BoxAction::Snippet);
        if ours {
            s.open_snippet(pane, tx);
        }
        ours
    })
}

impl State {
    /// The composer a snippet from `pane` goes to: one that takes files, not New message's.
    pub(super) fn snippet_key(&self, pane: Pane) -> Option<String> {
        self.upload_key(pane).filter(|key| key != NEW_MESSAGE_KEY)
    }

    /// The "+" menu's item.
    pub(super) fn snippet_item(&self, pane: Pane) -> Item {
        let item = Item::new("create-snippet", LABEL).icon(&icons::CODE);
        if self.snippet_key(pane).is_none() {
            return item;
        }
        item.on(move |s: &mut State, tx: &mut Tx| s.open_snippet(pane, tx))
    }

    /// The dialog with a long paste as its content, unless something was written in it.
    pub(super) fn open_pasted_snippet(&mut self, pane: Pane, pasted: Pasted, tx: &mut Tx) {
        self.open_snippet_with(pane, Some(pasted), tx);
    }

    pub(super) fn open_snippet(&mut self, pane: Pane, tx: &mut Tx) {
        self.open_snippet_with(pane, None, tx);
    }

    fn open_snippet_with(&mut self, pane: Pane, pasted: Option<Pasted>, tx: &mut Tx) {
        let Some(key) = self.snippet_key(pane) else {
            return;
        };
        if self.begin_modal().is_none() {
            return;
        }
        self.ac.clear();
        // Begun in another window, it goes on here.
        let begun: Vec<Draft> = (self.others.iter_mut())
            .filter_map(|w| w.snippet.give(&key))
            .collect();
        let drafts = &mut self.snippet.drafts;
        let draft = drafts.entry(key.clone()).or_insert_with(Draft::new);
        begun.into_iter().for_each(|d| draft.join(d));
        let locked = self.snippet_locked(&key);
        match pasted {
            _ if locked => {}
            Some(pasted) => {
                if let Some(d) = self.snippet.drafts.get_mut(&key) {
                    d.take_pasted(pasted);
                }
            }
            None => self.snippet_prefill(&key),
        }
        self.snippet.open = Some(Open { key, from: pane });
        tx.focus(CONTENT_KEY, true);
    }

    fn snippet_prefill(&mut self, key: &str) {
        let ws: &mut super::workspace::WsUi = self;
        if let (Some(draft), Some(edit)) =
            (ws.win.snippet.drafts.get_mut(key), ws.composers.get(key))
        {
            draft.take(edit);
        }
    }

    /// A send from `key` runs, or is about to.
    fn snippet_locked(&self, key: &str) -> bool {
        self.snippet.drafts.get(key).is_some_and(|d| d.asked)
            || matches!(self.snippet_phase(key), Some(SnippetPhase::Sending { .. }))
    }

    fn snippet_phase(&self, key: &str) -> Option<&SnippetPhase> {
        self.view.snippets.get(key).map(|s| &s.phase)
    }

    /// The send from `key` can still be stopped.
    fn snippet_can_stop(&self, key: &str) -> bool {
        match self.snippet_phase(key) {
            Some(SnippetPhase::Sending { can_cancel }) => *can_cancel,
            _ => self.snippet_locked(key),
        }
    }

    /// Closes the dialog and keeps what is filled in. A send that can be stopped is; one that
    /// cannot runs on.
    fn close_snippet(&mut self) {
        self.close_menu_keyed(MENU_KEY);
        let Some(Open { key, from }) = self.snippet.open.take() else {
            return;
        };
        if self.snippet_can_stop(&key) {
            self.command(Command::Snippet(SnippetCommand::Cancel {
                key: key.clone(),
            }));
        }
        if let Some(d) = self.snippet.drafts.get_mut(&key) {
            d.asked = false;
        }
        self.restore_focus(Return::Composer(from));
    }

    /// What is in the dialog can be sent now.
    fn snippet_ready(&self) -> bool {
        self.snippet.draft().is_some_and(|(key, d)| {
            !self.snippet_locked(key) && snippet_problem(&d.content.text).is_none()
        })
    }

    fn create_snippet(&mut self) {
        if !self.snippet_ready() {
            return;
        }
        let Some(key) = self.snippet.open.as_ref().map(|o| o.key.clone()) else {
            return;
        };
        let Some(d) = self.snippet.drafts.get_mut(&key) else {
            return;
        };
        d.asked = true;
        d.error = None;
        let draft = SnippetDraft {
            title: d.title.text.trim().to_string(),
            kind: d.kind,
            text: d.content.text.clone(),
        };
        self.command(Command::Snippet(SnippetCommand::Send { key, draft }));
    }

    /// A view was taken after `before`: handles each send that ended. The dialog stays with its
    /// conversation.
    pub(super) fn snippets_taken(&mut self, before: &ViewState) {
        let gone = matches!(
            self.view.status,
            Status::SignedOut { .. } | Status::NoSession
        );
        if gone || self.view.selected != before.selected {
            self.snippet.open = None;
            self.close_menu_keyed(MENU_KEY);
        }
        self.long_paste_left(before);
        let sends = self.view.snippets.clone();
        for (key, send) in sends.iter() {
            // Filled in in another window: that one takes the answer.
            let has = |w: &WinUi| w.snippet.drafts.contains_key(key);
            if !has(&self.win) && self.others.iter().any(has) {
                continue;
            }
            let handled = self.snippet.handled.get(key).copied().unwrap_or(0);
            if send.seq > handled {
                self.snippet_taken(key, send);
            }
        }
    }

    fn snippet_taken(&mut self, key: &str, send: &SnippetSend) {
        if let Some(d) = self.snippet.drafts.get_mut(key) {
            d.asked = false;
        }
        if matches!(send.phase, SnippetPhase::Sending { .. }) {
            return;
        }
        self.snippet.handled.insert(key.to_string(), send.seq);
        let shown = self.snippet.open.as_ref().is_some_and(|o| o.key == key);
        if send.phase == SnippetPhase::Sent {
            let sent = self.snippet.drafts.remove(key);
            if let Some(Draft {
                taken,
                pasted,
                content,
                ..
            }) = sent
            {
                // Rewritten here, the box's text was posted nowhere: it stays in the box.
                if let Some(p) = pasted.filter(|p| content.text.contains(&p.text)) {
                    self.remove_pasted(&p);
                } else if let Some((doc, text)) = taken
                    && content.text.contains(&text)
                {
                    self.clear_unchanged(key, &doc);
                }
            }
            if shown {
                self.close_snippet();
            }
        } else {
            if let Some(d) = self.snippet.drafts.get_mut(key) {
                d.error = send.phase.error().map(str::to_string);
            }
            if let Some(text) = send.phase.toast().filter(|_| !shown) {
                self.command(Command::ShowToast { text });
            }
        }
        self.command(Command::Snippet(SnippetCommand::Seen {
            key: key.to_string(),
            seq: send.seq,
        }));
    }

    /// Empties composer `key` if it still holds `doc`.
    fn clear_unchanged(&mut self, key: &str, doc: &Doc) {
        let Some(edit) = self.composers.get_mut(key) else {
            return;
        };
        if doc_from_edit(edit) == *doc {
            let focused = edit.focused;
            *edit = empty_edit();
            edit.focused = focused;
            self.draft_edited(key);
        }
    }

    /// The open dialog shows something else than with `before`.
    pub(super) fn snippet_moved(&self, before: &ViewState) -> bool {
        let open = self.snippet.open.as_ref();
        open.is_some_and(|o| self.view.snippets.get(&o.key) != before.snippets.get(&o.key))
    }

    fn open_snippet_types(&mut self, tx: &mut Tx) {
        let Some((_, d)) = self.snippet.draft() else {
            return;
        };
        let items = SNIPPET_TYPES.iter().map(|kind| {
            Item::new(format!("snippet-type-{}", kind.id), kind.label)
                .checked(kind.id == d.kind.id)
                .on(move |s: &mut State, tx: &mut Tx| {
                    if let Some(d) = s.snippet.draft_mut() {
                        d.kind = kind;
                    }
                    tx.focus(TYPE_KEY, true);
                })
        });
        let anchor = Anchor::Element {
            key: TYPE_KEY.into(),
            placement: Placement::BottomStart,
            gap: MENU_GAP,
        };
        let menu = Menu::new(MENU_KEY, anchor, items.collect())
            .width(CONTROL_MENU_W)
            .max_height(CONTROL_MENU_MAX_H)
            .choice();
        self.open_menu_at_choice(menu, tx);
    }

    /// The dialog's own keys, before a field sees them.
    fn snippet_dialog_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.key == Key::Escape && ev.mods == Mods::NONE {
            if self.menu_is_keyed(MENU_KEY) {
                self.close_menu_keyed(MENU_KEY);
                tx.focus(TYPE_KEY, true);
            } else {
                self.close_snippet();
            }
            return true;
        }
        let creates = keys::box_action(ev, tx) == Some(BoxAction::Send);
        if creates {
            self.create_snippet();
        }
        creates
    }
}

/// The dialog and its scrim, while open.
pub(super) fn view(s: &State, t: &Theme) -> Option<El> {
    let (key, d) = s.snippet.draft()?;
    let locked = s.snippet_locked(key);
    let head = row()
        .w_full()
        .center_y()
        .child(
            text(LABEL)
                .role("heading")
                .font(TextStyle::new(MODAL_TITLE_FONT, 900.0))
                .color(t.text_strong),
        )
        .child(spacer())
        .child({
            let x = modal::glyph_button("snippet-close", "Close", &icons::CLOSE_16, t, |s| {
                s.close_snippet()
            });
            // While it is sent, focus that loses its control must not land here.
            if locked { x.focusable(false) } else { x }
        });
    // While it is sent the fields take nothing.
    let dim = |e: El| {
        e.opacity(if locked {
            CONTROL_DISABLED_OPACITY
        } else {
            1.0
        })
        .opacity_motion(Motion::fade(Motion::SHORT, std::time::Duration::ZERO))
    };
    let title = text_input(&d.title, TextStyle::new(MODAL_FIELD_FONT, 400.0))
        .key(TITLE_KEY)
        .grow(1.0)
        .min_w(0.0)
        .color(t.text_body)
        .no_focus_ring()
        .label("Title")
        .single_line()
        .read_only(locked)
        .on_edit_opt(edit_access_opt(|s: &mut State| {
            s.snippet.draft_mut().map(|d| &mut d.title)
        }));
    let title = labelled("Title", Some("(optional)"), t)
        .child(dim(form_modal::field_frame(false, t).child(title)));
    let name = text(snippet_file_name(&d.title.text, d.kind))
        .key("snippet-file-name")
        .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
        .color(t.text_secondary)
        .truncate()
        .min_w(0.0);
    let kind = labelled("Type", None, t)
        .child(dim(type_box(d.kind, locked, t)))
        .child(name);
    let too_large = snippet_problem(&d.content.text) == Some(SnippetProblem::TooLarge);
    let content =
        labelled("Content", None, t).child(dim(content_box(&d.content, too_large, locked, t)));
    // Beside the buttons, so it is seen wherever the fields are scrolled.
    let state = match &d.error {
        _ if locked => Some((
            "snippet-sending",
            text("Creating the snippet\u{2026}")
                .role("status")
                .font(TextStyle::new(SECONDARY_FONT + z(1.0), 400.0))
                .color(t.text_secondary),
        )),
        _ if too_large => Some((
            "snippet-too-large",
            form_modal::error_line("snippet-too-large", SnippetProblem::TooLarge.text(), t),
        )),
        Some(why) => Some((
            "snippet-error",
            form_modal::error_line("snippet-error", why, t),
        )),
        None => None,
    };
    let cancel = (!locked || s.snippet_can_stop(key))
        .then_some(|s: &mut State, _: &mut Tx| s.close_snippet());
    let create = s
        .snippet_ready()
        .then_some(|s: &mut State, _: &mut Tx| s.create_snippet());
    let footer = row()
        .w_full()
        .gap(MODAL_BUTTON_GAP)
        .items_center()
        .child(
            fade_through_slot(state.map(|(id, e)| (id.to_string(), e)))
                .grow(1.0)
                .shrink()
                .min_w(0.0),
        )
        .child(modal::button_opt(
            "snippet-cancel",
            "Cancel",
            Kind::Outline,
            modal::MEDIUM,
            t,
            cancel,
        ))
        .child(modal::button_opt(
            "snippet-create",
            "Create",
            Kind::Primary,
            modal::MEDIUM,
            t,
            create,
        ));
    // A low window scrolls the fields only. The room at the sides is for their focus ring.
    let fields = col()
        .w_full()
        .gap(z(12.0))
        .px(RING)
        .py(RING)
        .children([title, kind, content]);
    let fields = row()
        .shrink()
        .min_h(0.0)
        .mx(-RING)
        .my(-RING)
        .child(bounds::scrolling(fields));
    let parts = col()
        .w_full()
        .shrink()
        .min_h(0.0)
        .gap(z(12.0))
        .on_key_preview(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| s.snippet_dialog_key(ev, tx))
        .children([head, fields, footer]);
    Some(modal::scrim_pinned(
        modal::Frame {
            key: "snippet-dialog".into(),
            scrim_key: "snippet-scrim".into(),
            role: "dialog",
            label: LABEL.into(),
            w: DIALOG_W,
            gap: 0.0,
            shadow: true,
        },
        t,
        [parts],
        |s| s.close_snippet(),
    ))
}

/// A field's column, under its label.
fn labelled(label: &'static str, note: Option<&'static str>, t: &Theme) -> El {
    let label = text(label)
        .font(TextStyle::new(MODAL_BODY_FONT, 700.0))
        .color(t.text_strong);
    let note = note.map(|n| {
        text(n)
            .font(TextStyle::new(MODAL_BODY_FONT, 400.0))
            .color(t.text_secondary)
    });
    let line = row().gap(z(4.0)).child(label).children(note);
    col().w_full().gap(z(6.0)).child(line)
}

fn type_box(kind: &SnippetType, locked: bool, t: &Theme) -> El {
    let frame = form_modal::field_frame(false, t)
        .key(TYPE_KEY)
        .role("button")
        .has_popup(HasPopup::Menu)
        .label(slack_core::menu_value_label(kind.label, "Type"))
        .child(
            text(kind.label)
                .font(TextStyle::new(MODAL_FIELD_FONT, 400.0))
                .color(t.text_body),
        )
        .child(spacer())
        .child(icon(&icons::CHEVRON_DOWN_11, CONTROL_CHEVRON).color(t.text_secondary));
    if locked {
        return clickable(frame, Color::TRANSPARENT, DISABLED).opacity(1.0);
    }
    let open = |s: &mut State, tx: &mut Tx| s.open_snippet_types(tx);
    clickable(frame, t.hover_pane, Some(open)).press_on_return()
}

fn content_box(edit: &TextEdit, error: bool, locked: bool, t: &Theme) -> El {
    let input = text_input(
        edit,
        TextStyle::new(CONTENT_FONT, 400.0)
            .mono()
            .lh(CONTENT_LINE_H),
    )
    .key(CONTENT_KEY)
    .grow(1.0)
    .min_w(0.0)
    .color(t.text_body)
    .no_focus_ring()
    .wrap_anywhere()
    .label("Content")
    .description(slack_core::TAB_IS_TEXT)
    .return_inserts_newline(true)
    .read_only(locked)
    .on_edit_opt(edit_access_opt(|s: &mut State| {
        s.snippet.draft_mut().map(|d| &mut d.content)
    }))
    // Tab is text here; Shift+Tab leaves the field.
    .on_key_preview(|s: &mut State, ev: &KeyEvent, _: &mut Tx| {
        if ev.key != Key::Tab || ev.mods != Mods::NONE {
            return false;
        }
        let Some(key) = s.snippet.open.as_ref().map(|o| o.key.clone()) else {
            return false;
        };
        let locked = s.snippet_locked(&key);
        if let Some(d) = s.snippet.draft_mut().filter(|_| !locked) {
            d.content.insert("\t");
        }
        !locked
    });
    form_modal::field_box(error, t)
        .py(z(8.0))
        .child(auto_grow(input, CONTENT_LINES, CONTENT_LINES))
}

/// For tests.
#[cfg(feature = "test-support")]
impl State {
    /// The open snippet dialog's title, type and content.
    pub fn snippet_fields(&self) -> Option<(&str, &str, &str)> {
        let (_, d) = self.snippet.draft()?;
        Some((&d.title.text, d.kind.id, &d.content.text))
    }
}
