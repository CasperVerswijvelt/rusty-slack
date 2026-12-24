//! The Scheduled view (D23): every scheduled message, soonest first. A row says when it goes, where
//! and what; on hover it offers Send now, Edit, Reschedule and Delete (which asks first). Up and
//! Down focus a row, Enter or Space open the same actions as a menu. Edit replaces the row's text
//! with the inline edit box. What the rows hold is `slack-core` view data.

use super::{State, error_line, loading};
use crate::ui::Pane;
use crate::ui::empty;
use crate::ui::{
    avatar,
    clickable::hover_action,
    format_strip::Field,
    icons,
    inline::{NO_HITS, content},
    menu::{Anchor, Item, Menu},
    message_parts::{EditSpec, edit_frame},
    modal,
    motion::Motion,
    richtext_edit::{doc_from_edit, edit_from_doc, lost_pill, stray_labels},
    theme::*,
};
use rune::{El, TextEdit, TextStyle, Tx, col, row, text};
use rune_kit::Placement;
use slack_core::{
    Command, Doc, EditOutcome, EditStatus, ScheduledCommand, ScheduledRow, THREAD_UNKNOWN,
    ViewData, ViewKind, ViewStatus, initial,
};
use std::time::Duration;

/// Key of the row action menu.
const MENU_KEY: &str = "scheduled-row-menu";

/// The scheduled message being edited in place.
pub(in crate::ui) struct ScheduledEdit {
    id: String,
    pub(in crate::ui) edit: TextEdit,
    /// The document as the field held it on open: saving it unchanged sends nothing.
    original: Doc,
    /// As Slack sent it: code blocks get their border and language back.
    source: Doc,
    /// `[unsupported]` labels the field held on open: see `Editing::strays`.
    strays: usize,
    /// Saving: the core's edit `seq` shown when Save was pressed; core tells how a newer one went.
    saving: Option<u64>,
}

/// The "Scheduled for" line's height: the avatar starts below it.
const WHEN_LINE_H: f32 = z(14.0);

/// The view's content and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, t: &Theme) -> (&'static str, El) {
    let rows = data.scheduled().map(|v| v.rows.as_slice()).unwrap_or(&[]);
    if rows.is_empty() {
        return match &data.state {
            ViewStatus::Error(msg) => (
                "error",
                error_line("view-error", msg, ViewKind::Scheduled, t),
            ),
            ViewStatus::Ready => ("empty", empty(t)),
            _ => ("loading", loading(t)),
        };
    }
    let list = col()
        .key("scheduled-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .children(rows.iter().enumerate().map(|(n, r)| {
            let focused = s.view_ui.keyed && s.focused_scheduled(rows) == Some(n);
            item(s, r, n > 0, focused, t)
        }));
    ("list", super::list_scroll("view-list").child(list))
}

/// Nothing scheduled: one centred line.
fn empty(t: &Theme) -> El {
    empty::block("view-empty").child(empty::line(
        "No scheduled messages",
        TextStyle::new(BODY_FONT, 400.0),
        t.text_secondary,
    ))
}

fn item(s: &State, r: &ScheduledRow, rule: bool, focused: bool, t: &Theme) -> El {
    let id = &r.id;
    let editing = s.scheduled_edit.as_ref().filter(|e| e.id == *id);
    let words = match editing {
        Some(e) => vec![edit_box(s, e, t)],
        None => content(
            s,
            r.spans.iter().map(|sp| (sp, NO_HITS)),
            false,
            false,
            false,
            t,
        ),
    };
    let header = row()
        .w_full()
        .min_w(0.0)
        .gap(z(5.0))
        .child(
            text(r.author.clone())
                .font(TextStyle::new(BODY_FONT, 700.0))
                .color(t.text_strong)
                .truncate(),
        )
        .child(
            text(r.destination.clone())
                .font(TextStyle::new(BODY_FONT, 400.0))
                .color(t.text_secondary)
                .truncate(),
        );
    let lines = col()
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .child(
            text(format!("Scheduled for {}", r.when_label))
                .key(format!("scheduled-when-{id}"))
                .font(TextStyle::new(SECONDARY_FONT, 400.0).lh(WHEN_LINE_H))
                .color(t.text_secondary),
        )
        .child(header)
        .children(words);
    let face = avatar::tile(
        s,
        r.avatar.as_ref(),
        initial(&r.author),
        AVATAR,
        AVATAR_RADIUS,
        BODY_FONT,
        (t.badge_text, t.badge_bg),
    )
    // Level with the author line, under "Scheduled for".
    .mt(WHEN_LINE_H);
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let (c, i) = (r.channel.clone(), r.id.clone());
    // Where it goes is unknown: only Delete works (D9).
    let on = r.editable;
    let actions = row()
        .key(format!("scheduled-actions-{id}"))
        .pin(
            None,
            Some(SCHEDULED_ROW_PAD_Y),
            Some(SCHEDULED_ROW_PAD_X),
            None,
        )
        .padding(TOOLBAR_PAD)
        .radius(TOOLBAR_RADIUS)
        .fill(t.popup_bg)
        .border(TOOLBAR_RING, t.popup_ring)
        .group_opacity(0.0, 1.0)
        .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade)
        .child(in_slack(
            hover_action(
                format!("scheduled-send-{id}"),
                "Send now",
                &icons::SEND_16,
                t,
                on.then(|| {
                    let (c, i) = (c.clone(), i.clone());
                    move |s: &mut State, _: &mut Tx| {
                        s.command(Command::Scheduled(ScheduledCommand::SendScheduledNow {
                            channel: c.clone(),
                            id: i.clone(),
                        }))
                    }
                }),
            ),
            on,
        ))
        .child(in_slack(
            hover_action(
                format!("scheduled-edit-{id}"),
                "Edit",
                &icons::PENCIL_16,
                t,
                on.then(|| {
                    let i = i.clone();
                    move |s: &mut State, tx: &mut Tx| s.start_scheduled_edit(&i, tx)
                }),
            ),
            on,
        ))
        .child(in_slack(
            hover_action(
                format!("scheduled-reschedule-{id}"),
                "Reschedule",
                &icons::CLOCK_16,
                t,
                on.then(|| {
                    let (c, i) = (c.clone(), i.clone());
                    move |s: &mut State, tx: &mut Tx| {
                        s.open_reschedule_modal(c.clone(), i.clone(), tx)
                    }
                }),
            ),
            on,
        ))
        .child(hover_action(
            format!("scheduled-delete-{id}"),
            "Delete",
            &icons::TRASH_16,
            t,
            Some(move |s: &mut State, tx: &mut Tx| {
                s.ask_delete_scheduled(c.clone(), i.clone(), tx)
            }),
        ));
    let line = row()
        .w_full()
        .min_h(SCHEDULED_ROW_MIN_H)
        .items_start()
        .px(SCHEDULED_ROW_PAD_X)
        .py(SCHEDULED_ROW_PAD_Y)
        .gap(AVATAR_GAP)
        .child(face)
        .child(lines);
    let line = match (editing.is_some(), focused) {
        (true, _) => line.fill(t.row_editing),
        (false, true) => line.fill(t.row_hover),
        _ => line,
    };
    col()
        .key(format!("scheduled-row-{id}"))
        .w_full()
        .hover_group()
        .hover_motion(fade, fade)
        // The rule sits over the row's top edge: a 1 px sibling between rows never drew.
        .children(rule.then(|| top_rule(format!("scheduled-divider-{id}"), t)))
        .child(line)
        // While its text is edited the row offers only the edit's own buttons.
        .children(editing.is_none().then_some(actions))
}

/// A disabled action of a row whose destination is unknown says where to do it instead.
fn in_slack(e: El, on: bool) -> El {
    if on { e } else { e.help(THREAD_UNKNOWN) }
}

/// Gives `item` its action only when `on`; else it stays disabled.
fn on_if(item: Item, on: bool, f: impl Fn(&mut State, &mut Tx) + 'static) -> Item {
    if on { item.on(f) } else { item }
}

/// The edit box in place of the row's text. Save waits while the doc is blank or saving.
fn edit_box(s: &State, e: &ScheduledEdit, t: &Theme) -> El {
    let spec = EditSpec {
        prefix: "scheduled-edit",
        label: "Edit scheduled message",
        field: Field::Scheduled,
        pane: Pane::Channel,
        access: |s| s.scheduled_edit.as_mut().map(|e| &mut e.edit),
        cancel: State::cancel_scheduled_edit,
        save: State::save_scheduled_edit,
        can_save: e.saving.is_none()
            && !lost_pill(&e.edit, e.strays)
            && !doc_from_edit(&e.edit).is_empty(),
        lost_pill: lost_pill(&e.edit, e.strays),
    };
    edit_frame(s, &e.edit, spec, t).mt(z(4.0))
}

impl ScheduledEdit {
    #[cfg(feature = "test-support")]
    pub(in crate::ui) fn id(&self) -> &str {
        &self.id
    }
}

/// Test seams.
#[cfg(feature = "test-support")]
impl State {
    /// The Scheduled view's row with the key focus, once a key showed it.
    pub fn scheduled_focus(&self) -> Option<String> {
        let rows = self.scheduled_rows();
        self.focused_scheduled(rows)
            .filter(|_| self.view_ui.keyed)
            .map(|at| rows[at].id.clone())
    }
}

impl State {
    /// Edits scheduled message `id` in place, its field focused.
    pub(in crate::ui) fn start_scheduled_edit(&mut self, id: &str, tx: &mut Tx) {
        self.menu = None;
        let Some(doc) = self
            .scheduled_rows()
            .iter()
            .find(|r| r.id == id)
            .map(|r| r.edit_doc.clone())
        else {
            return;
        };
        let mut edit = edit_from_doc(&doc, &self.view.pill_names);
        edit.focused = true;
        self.scheduled_edit = Some(ScheduledEdit {
            id: id.to_string(),
            // As the field holds it, so a save with no change compares equal.
            original: doc_from_edit(&edit),
            source: doc,
            strays: stray_labels(&edit),
            edit,
            saving: None,
        });
        tx.scroll_into_view(format!("scheduled-row-{id}"));
    }

    /// Enter or Save: sends the new text. Blank or saving does nothing; no change just closes.
    pub(in crate::ui) fn save_scheduled_edit(&mut self, _: &mut Tx) {
        let shown = self.scheduled_edit_status().map_or(0, |e| e.seq);
        let emoticons = self.settings.emoticons;
        let Some(e) = self.scheduled_edit.as_mut().filter(|e| e.saving.is_none()) else {
            return;
        };
        // Enter bypasses the disabled button.
        if lost_pill(&e.edit, e.strays) {
            return;
        }
        let doc = doc_from_edit(&e.edit);
        if doc.is_empty() {
            return;
        }
        if doc == e.original {
            self.scheduled_edit = None;
            return;
        }
        e.saving = Some(shown);
        let doc = crate::ui::emoticons::edited(emoticons, &e.source, doc);
        let (id, doc) = (e.id.clone(), doc.with_code_attrs_of(&e.source));
        self.command(Command::Scheduled(ScheduledCommand::EditScheduled {
            id,
            doc,
        }));
    }

    pub(in crate::ui) fn cancel_scheduled_edit(&mut self) {
        self.scheduled_edit = None;
    }

    /// A new view: the edit closes when its row is gone (sent, deleted, or the view closed) or
    /// core replaced it; a failed save keeps the text for another try.
    pub(in crate::ui) fn track_scheduled_edit(&mut self) {
        let Some(e) = &self.scheduled_edit else {
            return;
        };
        let answer = self
            .scheduled_edit_status()
            .filter(|s| s.id == e.id && e.saving.is_some_and(|base| s.seq > base))
            .map(|s| s.outcome);
        if !self.scheduled_rows().iter().any(|r| r.id == e.id)
            || answer == Some(EditOutcome::Replaced)
        {
            self.scheduled_edit = None;
        } else if answer == Some(EditOutcome::Failed)
            && let Some(e) = &mut self.scheduled_edit
        {
            e.saving = None;
        }
    }

    fn scheduled_edit_status(&self) -> Option<&EditStatus> {
        let data = self.view.view.as_ref()?;
        data.scheduled()?.edit.as_ref()
    }

    fn scheduled_rows(&self) -> &[ScheduledRow] {
        self.view
            .view
            .as_ref()
            .and_then(|d| d.scheduled())
            .map_or(&[], |v| v.rows.as_slice())
    }

    /// The focused row: its id while it is there, else the one now at its index.
    fn focused_scheduled(&self, rows: &[ScheduledRow]) -> Option<usize> {
        let at = self
            .view_ui
            .focus_id
            .as_ref()
            .and_then(|id| rows.iter().position(|r| r.id == *id))
            .unwrap_or(self.view_ui.focus_idx);
        (!rows.is_empty()).then(|| at.min(rows.len() - 1))
    }

    /// Up or Down: the first key shows the focus where it is, the next ones move it. False with
    /// no row.
    pub(super) fn move_scheduled_focus(&mut self, down: bool, tx: &mut Tx) -> bool {
        let rows = self.scheduled_rows();
        let Some(at) = self.focused_scheduled(rows) else {
            return false;
        };
        let to = match (self.view_ui.keyed, down) {
            (false, _) => at,
            (true, true) => (at + 1).min(rows.len() - 1),
            (true, false) => at.saturating_sub(1),
        };
        let id = rows[to].id.clone();
        tx.scroll_into_view(format!("scheduled-row-{id}"));
        self.view_ui.focus_id = Some(id);
        self.view_ui.focus_idx = to;
        true
    }

    /// Enter or Space on the focused row: its actions as a menu, the first one highlighted.
    /// False until a row shows the focus.
    pub(super) fn open_scheduled_menu(&mut self) -> bool {
        let rows = self.scheduled_rows();
        let Some(r) = self
            .focused_scheduled(rows)
            .filter(|_| self.view_ui.keyed)
            .map(|at| &rows[at])
        else {
            return false;
        };
        let (c, id, on) = (r.channel.clone(), r.id.clone(), r.editable);
        let items = vec![
            on_if(
                Item::new("scheduled-menu-send", "Send now").icon(&icons::SEND),
                on,
                {
                    let (c, id) = (c.clone(), id.clone());
                    move |s, _| {
                        s.command(Command::Scheduled(ScheduledCommand::SendScheduledNow {
                            channel: c.clone(),
                            id: id.clone(),
                        }))
                    }
                },
            ),
            on_if(
                Item::new("scheduled-menu-edit", "Edit").icon(&icons::PENCIL),
                on,
                {
                    let id = id.clone();
                    move |s, tx| s.start_scheduled_edit(&id, tx)
                },
            ),
            on_if(
                Item::new("scheduled-menu-reschedule", "Reschedule").icon(&icons::CLOCK),
                on,
                {
                    let (c, id) = (c.clone(), id.clone());
                    move |s, tx| s.open_reschedule_modal(c.clone(), id.clone(), tx)
                },
            ),
            Item::new("scheduled-menu-delete", "Delete")
                .icon(&icons::TRASH)
                .danger()
                .on({
                    let id = id.clone();
                    move |s, tx| s.ask_delete_scheduled(c.clone(), id.clone(), tx)
                }),
        ];
        let anchor = Anchor::Element {
            key: format!("scheduled-actions-{id}"),
            placement: Placement::BottomEnd,
            gap: MENU_GAP,
        };
        self.open_menu(Menu::new(MENU_KEY, anchor, items).target(&id).keyed());
        true
    }

    /// Opens the delete confirm, with Delete focused so Enter confirms.
    pub(in crate::ui) fn ask_delete_scheduled(&mut self, channel: String, id: String, tx: &mut Tx) {
        self.menu = None;
        self.confirm_scheduled = Some((channel, id));
        tx.focus(modal::DELETE_SCHEDULED_KEY, true);
    }

    pub(in crate::ui) fn scheduled_delete_confirmed(&mut self) {
        if let Some((channel, id)) = self.confirm_scheduled.take() {
            self.command(Command::Scheduled(ScheduledCommand::DeleteScheduled {
                channel,
                id,
            }));
        }
    }

    pub(in crate::ui) fn cancel_scheduled_delete(&mut self) {
        self.confirm_scheduled = None;
    }
}
