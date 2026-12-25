//! "Drafts & sent": its tabs, the Drafts rows and the keys of both lists. A row says where the
//! text belongs, when it changed and what it says; a click or Edit opens it there, and it can be
//! sent or deleted. Up and Down focus a row, Enter opens it, Space opens its actions as a menu.
//! What the rows hold is `slack-core` view data.

use super::{State, conversation_name, empty_state};
use crate::ui::{
    clickable::{clickable, hover_action},
    folds::row_fold,
    icons,
    menu::{Anchor, Item, Menu},
    motion::Motion,
    switcher, tabs,
    theme::*,
};
use rune::{El, Key, TextStyle, Tx, col, el, row, text};
use rune_kit::Placement;
use slack_core::{DraftRow, DraftsTab, SCHEDULING_AVAILABLE, ViewData, ViewKind, ViewState};
use std::time::Duration;

/// Key of the row action menu.
const MENU_KEY: &str = "drafts-row-menu";

const PREVIEW_LINES: usize = 2;

fn fold_id(key: &str) -> String {
    row_fold("drafts", key)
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
        .children(shown.into_iter().enumerate().map(|(n, (r, gone))| {
            let id = fold_id(&r.key);
            let item = item(s, r, n > 0, focused == Some(r.key.as_str()), t);
            let open = !gone || s.fold_waits(&id);
            switcher::fold(format!("fold-{id}"), open, item)
        }));
    (
        "list",
        super::list_scroll().key("drafts-scroll").child(list),
    )
}

/// "Voice message, 0:12".
fn recording_line(s: &State, r: &DraftRow) -> Option<String> {
    let rec = r.recording.as_ref()?;
    let what = match s.recording_clip_kind(&rec.id) {
        slack_core::ClipKind::Video => "Video",
        _ => "Voice",
    };
    let (min, sec) = (rec.seconds / 60, rec.seconds % 60);
    Some(format!("{what} message, {min}:{sec:02}"))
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
        .child(text(r.time.clone()).font(line_font).color(t.text_tertiary));
    let mut lines = col().w_full().min_w(0.0).gap(z(3.0)).child(header);
    if !r.text.is_empty() {
        lines = lines.child(
            text(r.text.clone())
                .font(TextStyle::new(BODY_FONT, 400.0).lh(BODY_LINE_H))
                .color(t.text_body)
                .wrap()
                .max_lines(PREVIEW_LINES),
        );
    }
    lines = lines.children(recording_line(s, r).map(|line| {
        text(line)
            .key(format!("draft-recording-{key}"))
            .font(line_font)
            .color(t.text_secondary)
    }));
    lines = lines.children(
        [r.files_label(), r.note.clone()]
            .into_iter()
            .flatten()
            .map(|line| text(line).font(line_font).color(t.text_secondary)),
    );
    let known = r.channel.is_some();
    let open = known.then(|| {
        let key = key.clone();
        move |s: &mut State| s.open_draft(&key, false)
    });
    let line = col()
        .key(format!("draft-open-{key}"))
        .role("button")
        .label(r.title.clone())
        .w_full()
        .px(SCHEDULED_ROW_PAD_X)
        .py(SCHEDULED_ROW_PAD_Y)
        .child(lines);
    let line = if focused {
        line.fill(t.row_hover)
    } else {
        line
    };
    let line = clickable(line, t.row_hover, open).w_full();
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    let busy = r.recording.as_ref().is_some_and(|x| x.busy);
    let send = (r.can_send && !busy).then(|| {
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
    let actions = row()
        .key(format!("draft-actions-{key}"))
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
        // A press on a disabled action must not open the draft under it.
        .on_press(|_: &mut State| {})
        .group_opacity(0.0, 1.0)
        .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade)
        .child(hover_action(
            format!("draft-edit-{key}"),
            "Edit",
            &icons::PENCIL_16,
            t,
            edit,
        ))
        .child(hover_action(
            format!("draft-send-{key}"),
            "Send",
            &icons::SEND_16,
            t,
            send,
        ))
        .child(hover_action(
            format!("draft-delete-{key}"),
            "Delete",
            &icons::TRASH_16,
            t,
            delete,
        ));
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

/// Gives `item` its action only when `on`; else it stays disabled.
fn on_if(item: Item, on: bool, f: impl Fn(&mut State, &mut Tx) + 'static) -> Item {
    if on { item.on(f) } else { item }
}

impl State {
    /// The focused row: its id while it is there, else the one now at its index.
    pub(super) fn focused_row(&self, ids: &[String]) -> Option<usize> {
        let at = (self.view_ui.focus_id.as_ref())
            .and_then(|id| ids.iter().position(|x| x == id))
            .unwrap_or(self.view_ui.focus_idx);
        (!ids.is_empty()).then(|| at.min(ids.len() - 1))
    }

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
                let to = match (self.view_ui.keyed, *key == Key::Down) {
                    (false, _) => at,
                    (true, true) => (at + 1).min(ids.len() - 1),
                    (true, false) => at.saturating_sub(1),
                };
                let prefix = if data.sent().is_some() {
                    "sent-row-"
                } else {
                    "draft-row-"
                };
                tx.scroll_into_view(format!("{prefix}{}", ids[to]));
                // A click leaves its control focused, and that one would take the next Enter.
                tx.blur();
                self.view_ui.focus_id = Some(ids[to].clone());
                self.view_ui.focus_idx = to;
                true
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
                self.open_draft_menu(&data.drafts()[at]);
                true
            }
            _ => false,
        }
    }

    fn open_draft_menu(&mut self, r: &DraftRow) {
        let busy = r.recording.as_ref().is_some_and(|x| x.busy);
        let known = r.channel.is_some();
        let act = |id: &str, label: &str, icon| {
            let key = r.key.clone();
            (Item::new(id, label).icon(icon), key)
        };
        let (edit, key) = act("drafts-menu-edit", "Edit", &icons::PENCIL);
        let edit = on_if(edit, known, move |s, _| s.open_draft(&key, false));
        let (send, key) = act("drafts-menu-send", "Send", &icons::SEND);
        let send = on_if(send, r.can_send && !busy, move |s, _| {
            s.open_draft(&key, true)
        });
        let (delete, key) = act("drafts-menu-delete", "Delete", &icons::TRASH);
        let delete = on_if(delete.danger(), !busy, move |s, tx| {
            s.ask_delete_draft(&key, tx)
        });
        let anchor = Anchor::Element {
            key: format!("draft-actions-{}", r.key),
            placement: Placement::BottomEnd,
            gap: MENU_GAP,
        };
        let items = vec![edit, send, delete];
        self.open_menu(Menu::new(MENU_KEY, anchor, items).target(&r.key).keyed());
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
