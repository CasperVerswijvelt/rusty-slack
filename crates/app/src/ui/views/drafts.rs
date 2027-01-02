//! "Drafts & sent": its tabs, the Drafts rows and the keys of both lists. A row says where the
//! text belongs, when it changed and what it says; a click or Edit opens it there, and it can be
//! sent or deleted. A message that failed says "Not sent"; its place has its Retry. A draft that
//! cannot be sent shows its whole text and can be copied. Up and Down focus a row, Enter opens
//! it, Space or a right click opens its actions as a menu. What the rows hold is `slack-core` view data.

use super::{State, action_strip, conversation_name, empty_state};
use crate::ui::{
    clickable::{clickable, hover_action},
    folds::row_fold,
    icons,
    menu::{Anchor, Item, Menu},
    message_row,
    motion::Motion,
    switcher, tabs,
    theme::*,
    tooltip,
};
use rune::{El, Key, TextStyle, Tx, col, el, row, text};
use rune_kit::Placement;
use slack_core::{DraftRow, DraftsTab, SCHEDULING_AVAILABLE, ViewData, ViewKind, ViewState};
use std::time::Duration;

/// Key of the row action menu.
const MENU_KEY: &str = "drafts-row-menu";

const PREVIEW_LINES: usize = 2;

/// What a row not laid out yet counts as.
const DRAFT_ROW_H: f32 = 76.0;

const COPIED: &str = "Text copied";

fn fold_id(key: &str) -> String {
    row_fold("drafts", key)
}

/// The key of the row's element in the virtual list.
fn list_key(key: &str) -> String {
    format!("fold-{}", fold_id(key))
}

/// The tabs under the header. Scheduled is one of them while scheduling is on.
pub(super) fn head(kind: ViewKind, t: &Theme) -> El {
    let all = [
        ("drafts", "Drafts", ViewKind::Drafts(DraftsTab::Drafts)),
        ("scheduled", "Scheduled", ViewKind::Scheduled),
        ("sent", "Sent", ViewKind::Drafts(DraftsTab::Sent)),
    ];
    let mut bar = row()
        .key("drafts-tabs")
        .w_full()
        .role("tablist")
        .px(GUTTER - SEARCH_TAB_PAD);
    for (slug, name, tab) in all {
        if tab == ViewKind::Scheduled && !SCHEDULING_AVAILABLE {
            continue;
        }
        let on = tab == kind;
        let label = row().center_y().px(SEARCH_TAB_PAD).grow(1.0).child(
            text(name)
                .font(TextStyle::new(
                    SEARCH_TAB_FONT,
                    if on { 700.0 } else { 600.0 },
                ))
                .color(if on { t.text_strong } else { t.text_secondary }),
        );
        bar = bar.child(tabs::tab(
            format!("drafts-tab-{slug}"),
            name,
            on,
            SEARCH_TABS_H,
            label,
            move |s: &mut State| s.open_view(tab),
            t,
        ));
    }
    bar
}

/// The Drafts tab's content and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, t: &Theme) -> (&'static str, El) {
    let rows = data.drafts();
    // The rows that left are drawn where they were until they have folded away.
    let mut shown: Vec<(&DraftRow, bool)> = rows.iter().map(|r| (r, false)).collect();
    for (at, gone) in &s.drafts.leaving {
        if s.fold_moving(&fold_id(&gone.key)) {
            shown.insert((*at).min(shown.len()), (gone, true));
        }
    }
    if shown.is_empty() {
        let line = "Messages you start and do not send are kept here.";
        return ("empty", empty_state("view-empty", "No drafts", line, t));
    }
    let focused = (s.view_ui.keyed)
        .then(|| s.focused_row(&row_ids(data)))
        .flatten()
        .map(|at| rows[at].key.as_str());
    let list = col()
        .key("draft-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(super::still())
        // A new row at the top shows; further down the rows in sight hold.
        .scroll_anchor_off_top()
        .virtualize(DRAFT_ROW_H)
        .children(shown.into_iter().enumerate().map(|(n, (r, gone))| {
            let id = fold_id(&r.key);
            let key = list_key(&r.key);
            let item = item(s, r, n > 0, focused == Some(r.key.as_str()), t);
            let open = !gone || s.fold_waits(&id);
            switcher::fold(key, open, item)
        }));
    let list = super::list_scroll().key("drafts-scroll").child(list);
    (
        "list",
        crate::ui::places::tabbed(
            crate::ui::places::keep_view(s, list, "draft-rows", ()),
            DraftsTab::Drafts,
        ),
    )
}

/// Whether the row's Send does something.
pub(in crate::ui) fn can_send(r: &DraftRow) -> bool {
    r.saved.map_or(r.can_send, |saved| saved.can_send)
}

fn item(s: &State, r: &DraftRow, rule: bool, focused: bool, t: &Theme) -> El {
    let key = r.key.clone();
    let line_font = TextStyle::new(SECONDARY_FONT, 400.0);
    let header = row()
        .w_full()
        .min_w(0.0)
        .gap(z(8.0))
        .center_y()
        .child(conversation_name(s, r.kind, &r.title, r.avatar.as_ref(), t))
        .child(tooltip::tip(
            text(r.time.clone()).font(line_font).color(t.text_tertiary),
            r.full_time.clone(),
            Vec::new(),
        ));
    let mut lines = col().w_full().min_w(0.0).gap(z(3.0)).child(header);
    let body = |words: &str| {
        text(words.to_string())
            .font(TextStyle::new(BODY_FONT, 400.0).lh(BODY_LINE_H))
            .color(t.text_body)
    };
    if let Some(full) = &r.full {
        lines = lines.child(body(full).key(format!("draft-full-{key}")).wrap_anywhere());
    } else if !r.text.is_empty() {
        lines = lines.child(body(&r.text).wrap().max_lines(PREVIEW_LINES));
    }
    lines = lines.children(r.recording.as_ref().map(|rec| {
        text(rec.label.clone())
            .key(format!("draft-recording-{key}"))
            .font(line_font)
            .color(t.text_secondary)
    }));
    lines = lines.children(
        [
            r.saved.map(|_| "Saved draft".to_string()),
            r.files_label(),
            r.note.clone(),
        ]
        .into_iter()
        .flatten()
        .map(|line| text(line).font(line_font).color(t.text_secondary)),
    );
    lines = lines.children(r.failed.map(|_| {
        text("Not sent")
            .key(format!("draft-failed-{key}"))
            .font(TextStyle::new(SECONDARY_FONT, 600.0))
            .color(t.danger)
    }));
    let known = r.channel.is_some();
    let open = known.then(|| {
        let key = key.clone();
        move |s: &mut State| s.open_draft(&key, false)
    });
    let line = col()
        .key(format!("draft-open-{key}"))
        .role("button")
        .label(r.a11y_label())
        .w_full()
        .px(SCHEDULED_ROW_PAD_X)
        .py(SCHEDULED_ROW_PAD_Y)
        .child(lines.a11y_hidden());
    let line = if focused {
        line.fill(t.row_hover)
    } else {
        line
    };
    let line = clickable(line, t.row_hover, open).w_full();
    let menu_key = key.clone();
    let line = line.on_secondary_press(move |s: &mut State, p, _: &mut Tx| {
        if let Some(r) = s.draft_row(&menu_key).cloned() {
            s.open_draft_menu(&r, Some((p.x, p.y)));
        }
    });
    let line = if focused {
        message_row::keyed(line, !s.frame.real_focus, t.focus_ring)
    } else {
        line
    };
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let busy = r.recording.as_ref().is_some_and(|x| x.busy);
    let send = (can_send(r) && !busy).then(|| {
        let key = key.clone();
        move |s: &mut State, _: &mut Tx| s.open_draft(&key, true)
    });
    let edit = known.then(|| {
        let key = key.clone();
        move |s: &mut State, _: &mut Tx| s.open_draft(&key, false)
    });
    let delete = (!busy).then(|| {
        let key = key.clone();
        move |s: &mut State, tx: &mut Tx| s.ask_delete_draft(&key, tx)
    });
    let copy = r.full.clone().map(|full| {
        let press = move |s: &mut State, tx: &mut Tx| {
            s.copy_confirmed(full.clone(), COPIED, tx);
        };
        hover_action(
            format!("draft-copy-{key}"),
            "Copy text",
            &icons::COPY_16,
            t,
            Some(press),
        )
        .label(r.action_label("Copy text of"))
    });
    // A failed message is no draft: its place has its Retry.
    let draft = r.failed.is_none();
    let actions = action_strip(format!("draft-actions-{key}"), t)
        .children(draft.then(|| {
            hover_action(
                format!("draft-edit-{key}"),
                "Edit",
                &icons::PENCIL_16,
                t,
                edit,
            )
            .label(r.action_label("Edit"))
        }))
        .children(draft.then(|| {
            hover_action(
                format!("draft-send-{key}"),
                "Send",
                &icons::SEND_16,
                t,
                send,
            )
            .label(r.action_label("Send"))
        }))
        .children(copy)
        .child(
            hover_action(
                format!("draft-delete-{key}"),
                "Delete",
                &icons::TRASH_16,
                t,
                delete,
            )
            .label(r.action_label("Delete")),
        );
    col()
        .key(format!("draft-row-{key}"))
        .w_full()
        .hover_group()
        .hover_motion(fade, fade)
        .children(rule.then(|| {
            el().key(format!("draft-divider-{key}"))
                .w_full()
                .h(CHROME_BORDER)
                .fill(t.divider)
        }))
        .child(line)
        .child(actions)
}

/// The ids of the shown list's rows, as the keyboard moves through them.
fn row_ids(data: &ViewData) -> Vec<String> {
    match data.sent() {
        Some(sent) => sent.rows.iter().map(super::sent::row_key).collect(),
        None => data.drafts().iter().map(|r| r.key.clone()).collect(),
    }
}

impl State {
    /// The keys of the Drafts and Sent lists. False: not ours.
    pub(super) fn drafts_view_key(&mut self, key: &Key, data: &ViewData, tx: &mut Tx) -> bool {
        let space = matches!(key, Key::Text(t) if t == " ");
        // A control the keyboard is on takes Enter and Space itself.
        if (space || *key == Key::Enter) && tx.focus_visible() && tx.focused().is_some() {
            return false;
        }
        let ids = row_ids(data);
        let Some(at) = self.focused_row(&ids) else {
            return false;
        };
        match key {
            Key::Up | Key::Down => {
                let row: fn(&str) -> String = if data.sent().is_some() {
                    |id| format!("sent-row-{id}")
                } else {
                    list_key
                };
                self.move_focus(row, &ids, *key == Key::Down, tx)
            }
            _ if !self.view_ui.keyed => false,
            Key::Enter => {
                match data.sent() {
                    Some(sent) => self.open_sent(&sent.rows[at]),
                    None => self.open_draft(&ids[at], false),
                }
                true
            }
            _ if space && data.sent().is_none() => {
                // The menu hangs from the row, which the wheel may have left behind.
                tx.scroll_into_view(list_key(&ids[at]));
                self.open_draft_menu(&data.drafts()[at], None);
                true
            }
            _ => false,
        }
    }

    /// The row's actions as a menu: at point `at` of a right click, else at the row's buttons
    /// for the keyboard.
    fn open_draft_menu(&mut self, r: &DraftRow, at: Option<(f32, f32)>) {
        let busy = r.recording.as_ref().is_some_and(|x| x.busy);
        let known = r.channel.is_some();
        let act = |id: &str, label: &str, icon| {
            let key = r.key.clone();
            (Item::new(id, label).icon(icon), key)
        };
        let (edit, key) = act("drafts-menu-edit", "Edit", &icons::PENCIL);
        let edit = edit.on_if(known, move |s, _| s.open_draft(&key, false));
        let (send, key) = act("drafts-menu-send", "Send", &icons::SEND);
        let send = send.on_if(can_send(r) && !busy, move |s, _| s.open_draft(&key, true));
        let (delete, key) = act("drafts-menu-delete", "Delete", &icons::TRASH);
        let delete = delete
            .danger()
            .on_if(!busy, move |s, tx| s.ask_delete_draft(&key, tx));
        let anchor = match at {
            Some((x, y)) => Anchor::Point(x, y),
            None => Anchor::Element {
                key: format!("draft-actions-{}", r.key),
                placement: Placement::BottomEnd,
                gap: MENU_GAP,
            },
        };
        let copy = r.copy.clone().map(|full| {
            Item::new("drafts-menu-copy", "Copy text")
                .icon(&icons::COPY_16)
                .on(move |s, tx| s.copy_confirmed(full.clone(), COPIED, tx))
        });
        let draft = r.failed.is_none();
        let items = [
            draft.then_some(edit),
            draft.then_some(send),
            copy,
            Some(delete),
        ];
        let items = items.into_iter().flatten().collect();
        let menu = Menu::new(MENU_KEY, anchor, items).target(&r.key);
        self.open_menu(if at.is_none() { menu.keyed() } else { menu });
    }

    /// A new view: a row that left the Drafts list on its own folds away. Several at once, as
    /// after a sync, land at once.
    pub(in crate::ui) fn fold_drafts(&mut self, before: &ViewState, tx: &mut Tx) {
        let view = self.view.clone();
        let rows = |v: &ViewState| {
            let shown = v
                .view
                .as_ref()
                .filter(|d| d.kind == ViewKind::Drafts(DraftsTab::Drafts));
            shown.map(|d| d.drafts().to_vec())
        };
        let (Some(was), Some(now)) = (rows(before), rows(&view)) else {
            self.drafts.leaving.clear();
            return;
        };
        let there = |key: &str| now.iter().any(|r| r.key == key);
        let mut leaving = std::mem::take(&mut self.drafts.leaving);
        leaving.retain(|(_, r)| !there(&r.key) && self.fold_moving(&fold_id(&r.key)));
        self.drafts.leaving = leaving;
        let mut gone = was.iter().enumerate().filter(|(_, r)| !there(&r.key));
        let (Some((at, row)), None) = (gone.next(), gone.next()) else {
            return;
        };
        if before.team_id == view.team_id && !Motion::reduced() {
            self.drafts.leaving.push((at, row.clone()));
            self.fold_flips(&fold_id(&row.key), tx);
        }
    }
}
