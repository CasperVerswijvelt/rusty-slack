//! Views: pane views shown in place of the message pane (Unreads, Threads) and side lists shown
//! in place of the channel sidebar (DMs, Activity; D21, `side.rs`). The header, the loading,
//! empty and error states and the keys. What a view shows is `slack-core` view data
//! (`ViewState.view`, `ViewState.side`); this draws it and sends commands. Opening a view swaps
//! instantly, as opening a conversation does; loading to content fades through (docs/motion.md).

mod activity;
mod dms;
mod drafts;
pub(super) mod files;
pub(in crate::ui) mod files_bar;
mod later;
mod people;
mod scheduled;
mod sent;
mod side;
mod side_controls;
mod side_hold;
mod threads;
mod unreads;
pub(super) use unreads::{FILTER_KEY, MARK_ALL_KEY};

pub(in crate::ui) use drafts::can_send;
mod thread_cards;
mod thread_reply;
pub(super) use thread_reply::line_key;

/// The key of the Threads view's scroll scope and content.
pub(super) const THREADS_SCOPE: &str = "view-threads";
pub(super) use files_bar::{FilesUi, picker as files_picker};
pub(super) use people::PeopleUi;
pub(super) use scheduled::ScheduledEdit;
pub(super) use side::column as side_column;
pub(super) use side_hold::SideHold;
pub(super) use thread_cards::info_in;

use super::{
    Slot, State, avatar, compact_row, empty, fit, icons, messages, modal, motion::Motion, switcher,
    theme::*, toast,
};
use rune::{
    El, ElementInfo, GrowthSpec, Key, KeyEvent, Mods, ScrollSpec, Spring, TextStyle, Tx, col, el,
    icon, row, spacer, text,
};
use slack_core::{
    ChannelKind, Command, DraftsTab, MessageLayout, ViewData, ViewKind, ViewStatus, initial,
};
use std::collections::HashSet;
use std::time::Duration;

/// What the UI keeps of the shown view, per workspace.
#[derive(Default)]
pub(super) struct ViewUi {
    /// Unreads: the focused group's conversation; Activity: the focused item's key. Kept while it
    /// is there.
    focus_id: Option<String>,
    /// Where the focus goes when `focus_id` is gone (its group was marked read).
    focus_idx: usize,
    /// Unreads: conversations whose group is folded.
    collapsed: HashSet<String>,
    /// The list reported that its end shows.
    at_end: bool,
    /// The item count the next Threads or Activity page was last asked for: one request per page.
    asked: Option<usize>,
    /// A key was pressed in the view: only then the focused group or item shows its fill.
    pub(super) keyed: bool,
    /// Activity and Later: the key of the row last opened.
    opened: Option<String>,
}

/// Where Up or Down takes the focus from `at` of `len` rows: the first key shows the focus
/// where it is, the next ones move it.
fn step(keyed: bool, down: bool, at: usize, len: usize) -> usize {
    match (keyed, down) {
        (false, _) => at,
        (true, true) => (at + 1).min(len - 1),
        (true, false) => at.saturating_sub(1),
    }
}

impl State {
    /// Opens view `kind` (`Home`: the channel sidebar and the conversation). Closes the search.
    /// A side list takes the keys: no composer keeps the focus.
    pub(super) fn open_view(&mut self, kind: ViewKind) {
        if !self.in_main() {
            return self.hand_to_main(move |s, _| s.open_view(kind));
        }
        self.search_closed_by_view();
        self.open.msg_focus = None;
        self.view_ui = ViewUi::default();
        if kind.is_side_list() || kind == ViewKind::Home {
            self.side_ui = ViewUi::default();
            // The cursor goes, also when the same list opens again, and so do the rows it held.
            self.side_hold.by_keys = false;
            self.drop_side_holds();
        }
        if kind.is_side_list() {
            for c in self.composers.values_mut() {
                c.focused = false;
            }
        }
        self.command(Command::OpenView(kind));
    }

    /// A pane view is shown in place of the conversation.
    pub(super) fn view_shown(&self) -> bool {
        self.view.view.is_some()
    }

    /// The kind of the side list shown in place of the channel sidebar (D21).
    pub(super) fn side_kind(&self) -> Option<ViewKind> {
        self.view.side.as_ref().map(|d| d.kind)
    }

    /// Called as `next` replaces the view: a view that opens or closes starts its own lists.
    pub(super) fn view_swapped(&mut self, next: &slack_core::ViewState) {
        let side = |v: &slack_core::ViewState| v.side.as_ref().map(|d| d.kind);
        if side(next) != side(&self.view) {
            self.side_ui.at_end = false;
            self.side_ui.asked = None;
        }
        let kind = |v: &slack_core::ViewState| v.view.as_ref().map(|d| d.kind);
        let other_team = next.team_id != self.view.team_id;
        if kind(next) == Some(ViewKind::People) && (other_team || kind(&self.view) != kind(next)) {
            self.people_appeared(next);
        }
        if kind(next) == kind(&self.view) {
            return;
        }
        self.files_ui.view_changed();
        // A pane view newly shown (opened, or reached by Back or Forward) must not sit under a
        // covering thread. Side lists replace the sidebar only: they never reach here.
        if kind(next).is_some_and(|k| !k.is_side_list()) {
            self.uncover_thread();
        }
        self.open.msg_focus = None;
        self.view_ui.at_end = false;
        self.view_ui.asked = None;
        // The conversation's list mounts again when the view closes: it reports afresh.
        self.open.at_bottom = None;
        self.open.reported = None;
    }

    /// Keys of a shown pane view, else of the Activity list while the composer is empty and not
    /// focused. Esc never marks a hidden conversation read; beside a side list Esc is the
    /// conversation's. False: not ours.
    pub(super) fn view_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let typing = self.search.field.focused
            || self.dm_query.focused
            || (self.view_kind() == Some(ViewKind::People) && self.people.field.focused);
        if ev.mods != Mods::NONE || self.overlay_open() || typing {
            return false;
        }
        // The keys are the edit field's; Esc cancels wherever the focus went.
        if self.scheduled_edit.is_some() {
            if ev.key == Key::Escape {
                self.cancel_scheduled_edit();
                return true;
            }
            return false;
        }
        // A message being edited has its own Up, Down and Esc, on a card too.
        if self.edit_focused() {
            return false;
        }
        // The keyboard's focus in the sidebar or the rail moves and presses there. A row left
        // focused by a click gives its keys to the view.
        let space = matches!(&ev.key, Key::Text(t) if t == " ");
        // Left and Right are the sidebar's on a section header only.
        let folds = matches!(ev.key, Key::Left | Key::Right)
            && tx
                .focused()
                .is_some_and(|k| k.starts_with("section-header-"));
        let own = space || folds || matches!(ev.key, Key::Up | Key::Down | Key::Enter);
        // Up and Down are a side list's only on its rows: from its header or tabs they move
        // the cursor. Enter and Space never leave the column.
        let side: &[&str] = match ev.key {
            Key::Up | Key::Down => &side_hold::ROWS,
            _ => &side_hold::COLUMNS,
        };
        if own
            && tx.focus_visible()
            && (tx.focus_within("sidebar-rows")
                || side.iter().any(|k| tx.focus_within(k))
                || tx.focus_within("rail"))
        {
            return false;
        }
        let Some(data) = self.view.view.clone() else {
            let activity = matches!(self.side_kind(), Some(ViewKind::Activity(_)));
            if !activity || self.composer_busy() || self.focused(self.pane(Slot::Channel)).is_some()
            {
                return false;
            }
            // Enter and Space act on the control the keyboard is on, if any.
            if (space || ev.key == Key::Enter) && tx.focus_visible() && tx.focused().is_some() {
                return false;
            }
            let used = self.activity_key(ev, tx);
            if used {
                self.side_ui.keyed = true;
            }
            return used;
        };
        let used = self.view_key_inner(ev, &data, tx);
        if used {
            self.view_ui.keyed = true;
        }
        used
    }

    /// The open conversation's composer has the focus or text, or the open edit has the focus.
    fn composer_busy(&self) -> bool {
        let composer = self
            .view
            .selected
            .as_ref()
            .and_then(|id| self.composers.get(id));
        let new_message = self.new_msg.as_ref().is_some_and(|n| n.focused());
        self.edit_focused()
            || new_message
            || composer.is_some_and(|c| c.focused || !c.text.is_empty())
    }

    fn view_key_inner(&mut self, ev: &KeyEvent, data: &slack_core::ViewData, tx: &mut Tx) -> bool {
        let data = data.clone();
        let space = matches!(&ev.key, Key::Text(t) if t == " ");
        match (&ev.key, data.kind) {
            (Key::Up | Key::Down | Key::Enter, ViewKind::Drafts(_)) => {
                self.drafts_view_key(&ev.key, &data, tx)
            }
            (_, ViewKind::Drafts(_)) if space => self.drafts_view_key(&ev.key, &data, tx),
            (Key::Up | Key::Down | Key::Enter | Key::Escape, ViewKind::Threads) => {
                self.threads_view_key(&ev.key, &data, tx)
            }
            (Key::Up | Key::Down, ViewKind::Scheduled) => {
                self.move_scheduled_focus(ev.key == Key::Down, tx)
            }
            (Key::Enter, ViewKind::Scheduled) => self.open_scheduled_menu(tx),
            (Key::Up | Key::Down, ViewKind::People) => {
                self.people_move(ev.key == Key::Down, tx);
                true
            }
            // A control the keyboard is on takes Enter itself.
            (Key::Enter, ViewKind::People) if !(tx.focus_visible() && tx.focused().is_some()) => {
                self.people_enter(tx);
                true
            }
            (Key::Escape, ViewKind::People) => {
                self.people_clear(tx);
                true
            }
            (_, ViewKind::Scheduled) if space => self.open_scheduled_menu(tx),
            (Key::Escape, ViewKind::Unreads) => {
                self.mark_focused_group(&data);
                true
            }
            // The search text goes first; then as the other views.
            (Key::Escape, ViewKind::Files) => {
                self.files_clear_text(tx);
                true
            }
            // Nothing to mark here, and the conversation behind is not open.
            (Key::Escape, _) => true,
            (Key::Up | Key::Down, ViewKind::Unreads) => {
                self.move_group_focus(&data, ev.key == Key::Down, tx)
            }
            (Key::Left | Key::Right, ViewKind::Unreads) => {
                self.fold_focused_group(&data, ev.key == Key::Left, tx)
            }
            _ => false,
        }
    }

    /// The thread pane's composer has the focus: letters are text, not keys.
    fn typing_in_thread(&self) -> bool {
        self.pane_info(self.pane(Slot::Thread))
            .is_some_and(|p| self.composers.get(&p.id).is_some_and(|c| c.focused))
    }

    /// Asks for the next Threads page when the end shows and one is waiting: once per page.
    pub(super) fn threads_page_if_needed(&mut self) {
        self.sent_page_if_needed();
        let Some(list) = self.view.view.as_ref().and_then(|d| d.threads()) else {
            return;
        };
        let items = list.items.len();
        if self.view_ui.at_end
            && list.has_more
            && !list.loading_more
            && self.view_ui.asked != Some(items)
        {
            self.view_ui.asked = Some(items);
            self.command(Command::LoadMoreThreads);
        }
    }

    /// The kind of the view shown.
    pub(super) fn view_kind(&self) -> Option<ViewKind> {
        self.view.view.as_ref().map(|d| d.kind)
    }

    /// The kind of the view shown. For tests.
    #[cfg(feature = "test-support")]
    pub fn shown_view(&self) -> Option<ViewKind> {
        self.view_kind()
    }
}

/// The title of the pane of view `kind`; `None` for a view without a pane.
pub(super) fn pane_title(kind: ViewKind) -> Option<&'static str> {
    Some(match kind {
        ViewKind::Unreads => "Unread messages",
        ViewKind::Threads => "Threads",
        ViewKind::Files => "Files",
        ViewKind::Scheduled if !slack_core::SCHEDULING_AVAILABLE => "Scheduled messages",
        ViewKind::Scheduled => "Drafts & sent",
        ViewKind::Drafts(_) => "Drafts & sent",
        ViewKind::People => "People",
        ViewKind::Home | ViewKind::Dms | ViewKind::Activity(_) | ViewKind::Later(_) => return None,
    })
}

/// The pane of the shown view, in place of the message pane; `None` while the conversation shows
/// (or a view whose pane is not drawn yet).
pub(super) fn pane(s: &State, t: &Theme) -> Option<El> {
    let data = s.view.view.as_ref()?;
    let title = pane_title(data.kind)?;
    let (slug, action, (id, body)) = match data.kind {
        ViewKind::Unreads => (
            "unreads",
            unreads::header_action(data, t),
            unreads::body(s, data, t),
        ),
        ViewKind::Threads => ("threads", None, threads::body(s, data, t)),
        ViewKind::Files => ("files", None, files::body(s, data, t)),
        // The tabs of "Drafts & sent" share one slug: the tab bar stays mounted.
        ViewKind::Scheduled if slack_core::SCHEDULING_AVAILABLE => {
            ("drafts", None, scheduled::body(s, data, t))
        }
        ViewKind::Scheduled => ("scheduled", None, scheduled::body(s, data, t)),
        ViewKind::Drafts(DraftsTab::Drafts) => ("drafts", None, drafts::body(s, data, t)),
        ViewKind::Drafts(DraftsTab::Sent) => ("drafts", None, sent::body(s, data, t)),
        ViewKind::People => (
            "people",
            None,
            people::body(s, data.people()?, &data.state, t),
        ),
        _ => return None,
    };
    let heading = text(title)
        .font(TextStyle::new(CHANNEL_TITLE_FONT, 700.0))
        .color(t.text_strong);
    let title_row = row()
        .key("view-header")
        .w_full()
        .h(VIEW_HEADER_H)
        .center_y()
        .px(CHANNEL_TITLE_INSET)
        .gap(SEARCH_HEADER_GAP)
        .children(crate::ui::list_over::button(s, t))
        .child(heading)
        .child(spacer())
        .children(action);
    let content = col()
        .w_full()
        .h_full()
        .fill(t.pane_bg)
        .child(title_row)
        .child(el().w_full().h(CHROME_BORDER).fill(t.divider))
        // Outside the fade: the controls stay while the list loads.
        .children((data.kind == ViewKind::Files).then(|| files_bar::controls(s, t)))
        .children(unreads::controls(data, t))
        .children(data.people().map(|p| people::head(s, p, t)))
        .children((slug == "drafts").then(|| drafts::head(data.kind, t)))
        .child(
            switcher::fade_through(id, body)
                .w_full()
                .grow(1.0)
                .min_h(0.0),
        )
        .child(toast::slot(s, t, None));
    // Opening a view swaps instantly, like opening a conversation.
    Some(
        switcher::instant(format!("view-{slug}"), content)
            .w_full()
            .h_full(),
    )
}

/// A heading in 15 px bold and a 13 px secondary line under it, centred in the pane.
fn empty_state(key: &'static str, heading: &str, line: &str, t: &Theme) -> El {
    empty::block(key)
        .gap(z(4.0))
        .child(empty::line(
            heading,
            TextStyle::new(VIEW_GROUP_FONT, 700.0),
            t.text_strong,
        ))
        .child(empty::line(
            line,
            TextStyle::new(SECONDARY_FONT, 400.0),
            t.text_secondary,
        ))
}

/// One line of copy centred in the pane.
fn message_line(key: &'static str, line: &str, t: &Theme) -> El {
    empty::message(key, line, t)
}

/// A view that failed to load, with the button that opens it again.
fn error_line(key: &'static str, msg: &str, kind: ViewKind, t: &Theme) -> El {
    let again = move |s: &mut State| s.open_view(kind);
    empty::failed(key, "view-retry", msg, true, Some(again), t)
}

/// Names a row that opens on a press. One whose text stays readable (links in it, or in Compact
/// the name in front of it) is a list item, which says what a press does: a button's name would
/// have to start with that text.
pub(in crate::ui) fn opening_row(e: El, readable: bool) -> El {
    if readable {
        e.role("listitem")
            .description(slack_core::OPENS_CONVERSATION)
    } else {
        e.role("button")
    }
}

/// The actions a hovered row shows at its right edge.
fn action_strip(key: String, t: &Theme) -> El {
    let fade = Motion::fade(Motion::SHORT, Duration::ZERO);
    row()
        .key(key)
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
        // A press on a disabled action must not open the row under it.
        .on_press(|_: &mut State| {})
        .role("group")
        .group_opacity(0.0, 1.0)
        .group_motion(Motion::fade(Motion::INSTANT, Duration::ZERO), fade)
}

/// The loading state: message-shaped placeholder rows.
fn loading(t: &Theme) -> El {
    messages::placeholders(t).key("view-loading")
}

/// One placeholder message row, for a group still loading.
fn loading_row(s: &State, t: &Theme) -> El {
    if s.settings.layout == MessageLayout::Compact {
        return compact_row::placeholder(s, 0, t);
    }
    let bar = |w: f32| el().w(w).h(z(9.0)).radius(z(4.0)).fill(t.divider);
    row()
        .w_full()
        .h(MESSAGE_HEADER_H)
        .pl(GUTTER)
        .gap(AVATAR_GAP)
        .child(
            el().size(AVATAR, AVATAR)
                .radius(AVATAR_RADIUS)
                .fill(t.divider),
        )
        .child(col().gap(z(6.0)).child(bar(z(90.0))).child(bar(z(240.0))))
}

/// Whether `e` is the scroll viewport of a pane view's list. Its body's fade gives it the id
/// `list` for a key; a side list has that too, outside the view's pane.
pub(super) fn is_list(e: &ElementInfo) -> bool {
    e.key.as_deref() == Some("list") && e.path.contains("/view-")
}

/// Rows that come and go at once: only their own folds move.
fn still() -> GrowthSpec {
    GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    }
}

/// The scroll container of a view's list: reports its end for the next page.
fn list_scroll() -> El {
    col()
        .w_full()
        .grow(1.0)
        .scroll(ScrollSpec::default())
        // Reports on a change only, and never rebuilds the view.
        .on_at_bottom_if(|s: &mut State, at| {
            s.view_ui.at_end = at;
            s.threads_page_if_needed();
            false
        })
}

/// A status line under a list ("Loading more…").
fn footer_line(key: String, line: &str, t: &Theme) -> El {
    row().key(key).w_full().h(VIEW_MORE_H).center().child(
        text(line.to_string())
            .font(TextStyle::new(SECONDARY_FONT, 400.0))
            .color(t.text_tertiary),
    )
}

/// The mention count pill of a group or item: always red. An unread-only marker is plain bold text.
fn count_pill(key: String, count: u32, t: &Theme) -> El {
    row()
        .key(key)
        .h(VIEW_BADGE_H)
        .min_w(VIEW_BADGE_H)
        .px(z(5.0))
        .radius(VIEW_BADGE_H / 2.0)
        .fill(t.count_bg)
        .center()
        .child(
            text(slack_core::badge_text(count))
                .font(TextStyle::new(z(10.0), 700.0))
                .color(t.count_text),
        )
}

/// A conversation's name, the one style of an Unreads group and a Threads card: `#name`, a lock
/// and the name, or the person's avatar tile and name; 15 px bold.
fn conversation_name(
    s: &State,
    kind: ChannelKind,
    title: &str,
    avatar: Option<&slack_core::MediaKey>,
    t: &Theme,
) -> El {
    let name = |n: &str| {
        text(n.to_string())
            .font(TextStyle::new(VIEW_GROUP_FONT, 700.0))
            .color(t.text_strong)
            .truncate()
    };
    let lead = match kind {
        ChannelKind::Channel => None,
        ChannelKind::PrivateChannel => {
            Some(icon(&icons::LOCK, VIEW_GROUP_GLYPH).color(t.text_secondary))
        }
        ChannelKind::Im | ChannelKind::Mpim => Some(avatar::tile(
            s,
            avatar,
            initial(title),
            VIEW_GROUP_AVATAR,
            z(3.0),
            z(8.0),
            (t.badge_text, t.badge_bg),
        )),
    };
    // A private channel's lock stands for the `#`.
    let shown = match kind {
        ChannelKind::PrivateChannel => title.trim_start_matches('#'),
        _ => title,
    };
    fit::fit(row().center_y().gap(z(6.0)))
        .children(lead)
        .child(name(shown))
}

/// A small outline button of a view.
fn small_button(
    key: String,
    label: &str,
    t: &Theme,
    action: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    modal::button(&key, label, modal::Kind::Outline, modal::SMALL, t, action)
}

/// A row of `data`'s state, when the whole view is not ready.
fn not_ready(data: &ViewData) -> Option<&ViewStatus> {
    (data.state != ViewStatus::Ready).then_some(&data.state)
}

impl State {
    /// Whether the row keyed `key` is the one opened, its conversation `channel` still shown.
    pub(in crate::ui) fn is_opened(&self, key: &str, channel: &str) -> bool {
        self.side_ui.opened.as_deref() == Some(key)
            && self.view.selected.as_deref() == Some(channel)
    }

    /// The key of the selected row of the side column's list, to scroll to: a virtual row out
    /// of sight is not mounted, so it cannot ask itself.
    pub(in crate::ui) fn opened_on(&self) -> Option<String> {
        let selected = || self.selected_row().map(str::to_string);
        let opened = || self.side_ui.opened.as_deref();
        match self.side_kind() {
            Some(ViewKind::Dms) => Some(side_hold::fold_key(side_hold::DMS, &selected()?)),
            Some(ViewKind::Activity(_)) => {
                let key = opened()?;
                let item = self.activity_list()?.items.iter().find(|i| i.key == key)?;
                self.is_opened(key, &item.channel)
                    .then(|| side_hold::fold_key(side_hold::ACTIVITY, key))
            }
            // Only a saved item still shown has a row to scroll to.
            Some(ViewKind::Later(_)) => {
                let key = opened()?;
                let items = self.view.side.as_ref()?.later()?;
                let item = items.iter().find(|i| later::item_key(i) == key)?;
                self.is_opened(key, &item.channel).then(|| key.to_string())
            }
            _ => selected(),
        }
    }

    pub(in crate::ui) fn row_opened(&mut self, key: &str) {
        self.side_ui.opened = Some(key.to_string());
    }

    /// The focused row: its id while it is there, else the one now at its index.
    pub(in crate::ui) fn focused_row(&self, ids: &[String]) -> Option<usize> {
        let at = (self.view_ui.focus_id.as_ref())
            .and_then(|id| ids.iter().position(|x| x == id))
            .unwrap_or(self.view_ui.focus_idx);
        (!ids.is_empty()).then(|| at.min(ids.len() - 1))
    }

    /// Up or Down among the rows `ids`, as [`step`] does; `key` names a row's element in the
    /// list, which is the one a virtual list can scroll to. False with no row.
    fn move_focus(
        &mut self,
        key: impl Fn(&str) -> String,
        ids: &[String],
        down: bool,
        tx: &mut Tx,
    ) -> bool {
        let Some(at) = self.focused_row(ids) else {
            return false;
        };
        let to = step(self.view_ui.keyed, down, at, ids.len());
        // A control left focused would be read instead of the row, and take the next Enter.
        tx.blur();
        tx.scroll_into_view(key(&ids[to]));
        self.view_ui.focus_id = Some(ids[to].clone());
        self.view_ui.focus_idx = to;
        true
    }
}
