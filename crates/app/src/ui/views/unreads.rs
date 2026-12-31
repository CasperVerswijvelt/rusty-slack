//! The Unreads view (D10): a group per conversation with unread messages, mentions first, each
//! with its messages after the read cursor. The list is virtual: a group is a header and its rows.
//! Up and Down move the focused group, Esc marks it read, Left and Right fold it.

use super::{
    State, conversation_name, count_pill, empty_state, loading, loading_row, small_button,
};
use crate::ui::announce::say;
use crate::ui::{
    channel_browser::chooser,
    clickable::clickable,
    compact_row, empty, fit,
    menu::{Anchor, Item, Menu},
    message_row, messages,
    motion::Motion,
    switcher,
    theme::*,
};
use rune::{Color, El, GrowthSpec, Spring, TextStyle, Tx, col, el, row, text};
use rune_kit::Placement;
use slack_core::{
    Command, MessageLayout, SideChoice, UnreadEmpty, UnreadFilter, UnreadGroup, UnreadSection,
    UnreadSort, ViewData, ViewKind, ViewStatus, has_links,
};
use slack_core::{unreads_filter_said, unreads_sort_said};
use std::borrow::Cow;

const SORT_KEY: &str = "unreads-sort";
const SECTIONS_KEY: &str = "unreads-sections";
pub(in crate::ui) const FILTER_KEY: &str = "unreads-filter";
pub(in crate::ui) const MARK_ALL_KEY: &str = "unreads-mark-all";

/// One line of the flattened list.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Entry {
    Header(usize),
    Row(usize, usize),
    Loading(usize),
    Failed(usize),
    Empty(usize),
    /// Everything under the header in one piece, so that it folds as one. Only while it moves.
    Block(usize),
}

/// Lines under an open group's header.
fn lines(g: &UnreadGroup) -> usize {
    match g.state {
        ViewStatus::Ready => g.rows.len().max(1),
        _ => 1,
    }
}

/// Line `i` under group `gi`'s header.
fn line_entry(groups: &[UnreadGroup], gi: usize, i: usize) -> Entry {
    let g = &groups[gi];
    match g.state {
        ViewStatus::Loading => Entry::Loading(gi),
        ViewStatus::Error(_) => Entry::Failed(gi),
        ViewStatus::Ready if g.rows.is_empty() => Entry::Empty(gi),
        ViewStatus::Ready => Entry::Row(gi, i),
    }
}

/// Entries under group `g`'s header.
fn body_len(s: &State, g: &UnreadGroup) -> usize {
    if s.fold_moving(&g.channel) {
        1
    } else if s.view_ui.collapsed.contains(&g.channel) {
        0
    } else {
        lines(g)
    }
}

fn entry(s: &State, groups: &[UnreadGroup], mut i: usize) -> Option<Entry> {
    for (gi, g) in groups.iter().enumerate() {
        let body = body_len(s, g);
        if i == 0 {
            return Some(Entry::Header(gi));
        }
        i -= 1;
        if i < body {
            return Some(if s.fold_moving(&g.channel) {
                Entry::Block(gi)
            } else {
                line_entry(groups, gi, i)
            });
        }
        i -= body;
    }
    None
}

/// Whether a moving group's block is open: until it has mounted, as the group was.
fn block_open(s: &State, channel: &str) -> bool {
    let open = !s.view_ui.collapsed.contains(channel);
    open != s.fold_waits(channel)
}

fn key(groups: &[UnreadGroup], e: Entry) -> String {
    match e {
        Entry::Header(g) => format!("unread-header-{}", groups[g].channel),
        Entry::Row(g, r) => format!("unread-row-{}-{}", groups[g].channel, groups[g].rows[r].ts),
        Entry::Loading(g) => format!("unread-loading-{}", groups[g].channel),
        Entry::Failed(g) => format!("unread-failed-{}", groups[g].channel),
        Entry::Empty(g) => format!("unread-empty-{}", groups[g].channel),
        Entry::Block(g) => format!("unread-body-{}", groups[g].channel),
    }
}

/// The header's button: marks read what the filter and sections show; the toast offers Undo. Not shown
/// with nothing to mark.
pub(super) fn header_action(data: &ViewData, t: &Theme) -> Option<El> {
    let list = data.unread_list()?;
    let scope = list.scope();
    list.can_mark().then(|| {
        small_button(MARK_ALL_KEY.into(), scope.mark_label(), t, move |s, tx| {
            s.ask_mark(scope.clone());
            // Without the dialog, which hands the focus on itself.
            if s.confirm_mark_all.is_none() {
                s.keep_unreads_focus(tx);
            }
        })
    })
}

/// The Sort, Filter and Sections choosers, under the title.
pub(super) fn controls(data: &ViewData, t: &Theme) -> Option<El> {
    let list = data.unread_list()?;
    let (sort, filter) = (list.sort, list.filter);
    let sorter = chooser(
        SORT_KEY,
        format!("Sort: {}", sort.label()),
        t,
        move |s, tx| {
            let items = UnreadSort::ALL
                .map(|k| (k.label(), k == sort, SideChoice::UnreadSort(k)))
                .to_vec();
            s.open_unreads_menu(SORT_KEY, items, tx.by_keys());
        },
    );
    let filterer = chooser(
        FILTER_KEY,
        format!("Filter: {}", filter.label()),
        t,
        move |s, tx| {
            let items = UnreadFilter::ALL
                .map(|k| (k.label(), k == filter, SideChoice::UnreadFilter(k)))
                .to_vec();
            s.open_unreads_menu(FILTER_KEY, items, tx.by_keys());
        },
    );
    let choices = list.sections.clone();
    let sections = chooser(SECTIONS_KEY, list.sections_label(), t, move |s, tx| {
        s.open_sections_menu(choices.clone(), tx.by_keys());
    });
    Some(
        row()
            .key("unreads-controls")
            .flex_wrap()
            .w_full()
            .px(CHANNEL_TITLE_INSET)
            .py(z(4.0))
            .gap(z(8.0))
            .center_y()
            .child(sorter)
            .child(filterer)
            .child(sections),
    )
}

/// The view with no group: caught up, or why not.
fn nothing(empty: UnreadEmpty, heading: &'static str, t: &Theme) -> (&'static str, El) {
    let (id, heading, line) = match empty {
        // Slack's copy.
        UnreadEmpty::CaughtUp => (
            "empty",
            "You're all caught up",
            "You've read all your messages.",
        ),
        UnreadEmpty::Filtered => (
            "filtered",
            heading,
            "Other conversations have unread messages.",
        ),
        UnreadEmpty::More => ("more", "More unread messages", "There is more to read."),
    };
    let mut block = empty_state("view-empty", heading, line, t);
    match empty {
        UnreadEmpty::CaughtUp => {}
        UnreadEmpty::Filtered => {
            block = block.child(small_button(
                "unreads-show-all".into(),
                "Show all",
                t,
                |s, tx| {
                    s.command(Command::ChooseUnreadSection(None));
                    s.choose_unreads(SideChoice::UnreadFilter(UnreadFilter::All), tx);
                    s.keep_unreads_focus(tx);
                },
            ));
        }
        UnreadEmpty::More => {
            block = block.child(small_button(
                "unreads-show-more".into(),
                "Show them",
                t,
                |s, tx| {
                    s.open_view(ViewKind::Unreads);
                    s.keep_unreads_focus(tx);
                },
            ));
        }
    }
    (id, block)
}

/// The view's content and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, t: &Theme) -> (&'static str, El) {
    let groups = data.unreads();
    if data.state == ViewStatus::Loading {
        return ("loading", loading(t));
    }
    if let Some(list) = data.unread_list()
        && let Some(empty) = list.empty
    {
        return nothing(empty, list.empty_heading(), t);
    }
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let n = groups.iter().map(|g| 1 + body_len(s, g)).sum();
    let mut rows = col()
        .key("unread-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            n,
            compact_row::estimate(s, VIEW_ROW_EST),
            |s: &State, i| {
                let key = s.view_state().view.as_ref().and_then(|d| {
                    let g = d.unreads();
                    entry(s, g, i).map(|e| key(g, e))
                });
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, i| {
                let Some(d) = s.view_state().view.as_ref() else {
                    return el();
                };
                let g = d.unreads();
                match entry(s, g, i) {
                    Some(e) => line(s, g, e, &t),
                    None => el(),
                }
            },
        );
    // A block holds a whole group: its estimate says so, or the list's length would jump.
    if !s.folding.is_empty() {
        rows = rows.virtual_row_estimates(|s: &State, i| {
            let g = s.view_state().view.as_ref()?.unreads();
            match entry(s, g, i)? {
                Entry::Block(gi) if block_open(s, &g[gi].channel) => {
                    Some(lines(&g[gi]) as f32 * compact_row::estimate(s, VIEW_ROW_EST))
                }
                _ => None,
            }
        });
    }
    let list = super::list_scroll().child(rows);
    let list = crate::ui::places::keep_view(
        s,
        list,
        "unread-rows",
        data.unread_list().map(|l| (l.sort, l.filter)),
    );
    ("list", list)
}

fn line(s: &State, groups: &[UnreadGroup], e: Entry, t: &Theme) -> El {
    match e {
        Entry::Header(g) => header(s, groups, g, t),
        Entry::Block(g) => {
            let id = &groups[g].channel;
            let open = block_open(s, id);
            let rows = col().w_full().children(
                (0..lines(&groups[g])).map(|i| line(s, groups, line_entry(groups, g, i), t)),
            );
            switcher::fold(key(groups, e), open, rows)
        }
        Entry::Row(g, r) => {
            let (channel, m) = (groups[g].channel.clone(), &groups[g].rows[r]);
            let ts = m.ts.clone();
            let thread = m.thread_ts.clone().filter(|root| *root != m.ts);
            // Opens its conversation on the message, as a search result does.
            clickable(
                super::opening_row(
                    messages::view_message(s, m, t),
                    has_links(&m.spans) || s.settings.layout == MessageLayout::Compact,
                )
                .label(m.a11y_label(s.today)),
                t.row_hover,
                Some(move |s: &mut State| {
                    s.jump_to_message(channel.clone(), ts.clone(), thread.clone())
                }),
            )
            .w_full()
        }
        Entry::Loading(_) => col()
            .w_full()
            .child(loading_row(s, t))
            .child(loading_row(s, t)),
        Entry::Failed(g) => {
            let ViewStatus::Error(msg) = &groups[g].state else {
                return el();
            };
            error_row(&groups[g].channel, msg, t)
        }
        Entry::Empty(_) => row().w_full().h(VIEW_MORE_H).px(GUTTER).center_y().child(
            text("No new messages")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        ),
    }
}

/// A failed group in one line, with the button that opens the view again.
fn error_row(channel: &str, msg: &str, t: &Theme) -> El {
    empty::failed(
        &format!("unread-failed-{channel}"),
        &format!("unread-retry-{channel}"),
        msg,
        false,
        Some(|s: &mut State| s.open_view(ViewKind::Unreads)),
        t,
    )
    .min_h(VIEW_MORE_H)
    .px(GUTTER)
}

/// The key of a group header's button.
fn head_key(channel: &str) -> String {
    format!("unread-toggle-{channel}")
}

/// Chevron, the conversation's glyph and name, its mention count; then Mark as read. A click
/// folds or opens the group.
fn header(s: &State, groups: &[UnreadGroup], gi: usize, t: &Theme) -> El {
    let g = &groups[gi];
    // The caret turns with the block, not with the hand-over to it.
    let folded = !block_open(s, &g.channel);
    let focused = s.view_ui.keyed && s.focused_group(groups) == Some(gi);
    let id = g.channel.clone();
    let mut left = fit::fit(row().w(0.0).grow(1.0).h(VIEW_GROUP_H))
        .center_y()
        .gap(z(6.0))
        .pl(GUTTER)
        .child(switcher::caret(VIEW_GROUP_GLYPH, folded).color(t.text_secondary))
        .child(conversation_name(s, g.kind, &g.title, g.avatar.as_ref(), t).a11y_hidden());
    if g.more {
        left = left.child(
            text("Showing the first 20 unread")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_secondary)
                // Takes what the name leaves, so the name never gives way to it.
                .w(0.0)
                .grow(1.0)
                .truncate()
                .a11y_hidden(),
        );
    }
    if g.mentions > 0 {
        let pill = count_pill(format!("unread-count-{}", g.channel), g.mentions, t);
        left = left.child(pill.a11y_hidden());
    }
    let mut left = clickable(
        left.key(head_key(&g.channel))
            .role("button")
            .label(g.a11y_label())
            .expanded(!folded),
        if focused {
            Color::TRANSPARENT
        } else {
            t.row_hover
        },
        Some(move |s: &mut State, tx: &mut Tx| s.toggle_group(&id, tx)),
    );
    if focused {
        left = message_row::keyed(left, !s.frame.real_focus, t.focus_ring);
    }
    let mark = g.channel.clone();
    let mark_label = g.mark_read_label();
    let mut line = row()
        .w_full()
        .h(VIEW_GROUP_H)
        .center_y()
        .pr(GUTTER)
        .gap(z(8.0))
        .child(left)
        .child(
            small_button(
                format!("unread-mark-{}", g.channel),
                "Mark as read",
                t,
                move |s, tx| {
                    s.pass_group_focus(&mark, tx);
                    s.command(Command::MarkGroupRead {
                        channel: mark.clone(),
                    })
                },
            )
            .label(mark_label),
        );
    if focused {
        line = line.fill(t.row_hover);
    }
    // The rule above separates it from the group before.
    col()
        .w_full()
        .child(hairline(t.divider).w_full())
        .child(line)
}

impl State {
    /// Another choice lists other groups: from the first one.
    fn back_to_top(&mut self, tx: &mut Tx) {
        self.view_ui.focus_id = None;
        self.view_ui.focus_idx = 0;
        tx.scroll_to_y("unread-rows", 0.0);
    }

    /// Sends a new sort or filter: the list starts over at the top.
    fn choose_unreads(&mut self, choice: SideChoice, tx: &mut Tx) {
        self.back_to_top(tx);
        match choice {
            SideChoice::UnreadSort(k) => say(unreads_sort_said(k), tx),
            SideChoice::UnreadFilter(f) => say(unreads_filter_said(f), tx),
            _ => {}
        }
        self.command(Command::SetSideChoice(choice));
    }

    /// A button that goes with what it did leaves the keys' focus on the Filter control.
    fn keep_unreads_focus(&mut self, tx: &mut Tx) {
        if tx.by_keys() {
            tx.focus(FILTER_KEY, true);
        }
    }

    /// Pressed by the keys, a group's Mark as read goes with the group: the focus goes to the
    /// next one's header, else the one before, else the Filter control.
    fn pass_group_focus(&mut self, channel: &str, tx: &mut Tx) {
        if !tx.by_keys() {
            return;
        }
        let Some(d) = self.view.view.clone() else {
            return;
        };
        let groups = d.unreads();
        let Some(at) = groups.iter().position(|g| g.channel == channel) else {
            return;
        };
        let to = (at + 1 < groups.len()).then_some(at + 1);
        match to.or_else(|| at.checked_sub(1)) {
            Some(to) => {
                self.focus_group(groups, to);
                let id = &groups[to].channel;
                tx.scroll_into_view(format!("unread-header-{id}"));
                tx.focus_when_shown(head_key(id), true);
            }
            None => self.keep_unreads_focus(tx),
        }
    }

    /// The menu of `button`.
    fn open_unreads_menu(
        &mut self,
        button: &'static str,
        choices: Vec<(&'static str, bool, SideChoice)>,
        by_key: bool,
    ) {
        let pick = move |s: &mut State, choice, tx: &mut Tx| {
            s.choose_unreads(choice, tx);
            if tx.by_keys() {
                tx.focus(button, true);
            }
        };
        self.open_chooser_menu(button, Placement::BottomStart, choices, by_key, pick);
    }

    /// The sections the view can be limited to; a pick adds or drops one.
    fn open_sections_menu(&mut self, choices: Vec<UnreadSection>, by_key: bool) {
        let pick = |id: Option<String>| {
            move |s: &mut State, tx: &mut Tx| {
                s.back_to_top(tx);
                s.command(Command::ChooseUnreadSection(id.clone()));
                if tx.by_keys() {
                    tx.focus(SECTIONS_KEY, true);
                }
            }
        };
        let none = !choices.iter().any(|c| c.on);
        let all = Item::new("unreads-sections-all", "All sections").checked(none);
        let mut items = vec![all.on(pick(None)), Item::separator()];
        items.extend(choices.into_iter().enumerate().map(|(i, c)| {
            Item::new(format!("unreads-sections-{i}"), c.title)
                .checked(c.on)
                .on(pick(Some(c.id)))
        }));
        let anchor = Anchor::Element {
            key: SECTIONS_KEY.into(),
            placement: Placement::BottomStart,
            gap: MENU_GAP,
        };
        let menu = Menu::new("unreads-sections-menu", anchor, items).target(SECTIONS_KEY);
        self.open_menu(if by_key { menu.keyed() } else { menu });
    }

    /// The focused group: its conversation while it is there, else the one now at its index.
    pub(super) fn focused_group(&self, groups: &[UnreadGroup]) -> Option<usize> {
        let at = self
            .view_ui
            .focus_id
            .as_ref()
            .and_then(|id| groups.iter().position(|g| g.channel == *id))
            .unwrap_or(self.view_ui.focus_idx);
        (!groups.is_empty()).then(|| at.min(groups.len() - 1))
    }

    fn focus_group(&mut self, groups: &[UnreadGroup], i: usize) {
        self.view_ui.focus_id = Some(groups[i].channel.clone());
        self.view_ui.focus_idx = i;
    }

    /// Up or Down. False with no group.
    pub(super) fn move_group_focus(&mut self, data: &ViewData, down: bool, tx: &mut Tx) -> bool {
        let groups = data.unreads();
        let Some(at) = self.focused_group(groups) else {
            return false;
        };
        let to = super::step(self.view_ui.keyed, down, at, groups.len());
        // As `move_focus`: a control left focused would be read instead of the group.
        tx.blur();
        tx.scroll_into_view(format!("unread-header-{}", groups[to].channel));
        self.focus_group(groups, to);
        true
    }

    /// Esc: marks the focused group read and moves the focus on, so another Esc takes the next.
    pub(super) fn mark_focused_group(&mut self, data: &ViewData) {
        let groups = data.unreads();
        let Some(at) = self.focused_group(groups) else {
            return;
        };
        let channel = groups[at].channel.clone();
        self.command(Command::MarkGroupRead { channel });
        match (groups.get(at + 1), at.checked_sub(1)) {
            (Some(next), _) => {
                self.view_ui.focus_id = Some(next.channel.clone());
                self.view_ui.focus_idx = at;
            }
            (None, Some(prev)) => {
                self.view_ui.focus_id = Some(groups[prev].channel.clone());
                self.view_ui.focus_idx = prev;
            }
            (None, None) => self.view_ui.focus_id = None,
        }
    }

    /// Left folds the focused group, Right opens it.
    pub(super) fn fold_focused_group(&mut self, data: &ViewData, fold: bool, tx: &mut Tx) -> bool {
        let groups = data.unreads();
        let Some(at) = self.focused_group(groups) else {
            return false;
        };
        let channel = groups[at].channel.clone();
        self.focus_group(groups, at);
        self.set_folded(&channel, fold, tx);
        if fold {
            // Its header may be scrolled off above, where the folded group would stay.
            tx.scroll_into_view(format!("unread-header-{channel}"));
        }
        true
    }

    /// A click on a group's header: folds or opens it and focuses it.
    pub(super) fn toggle_group(&mut self, channel: &str, tx: &mut Tx) {
        let Some(d) = self.view.view.clone() else {
            return;
        };
        if let Some(i) = d.unreads().iter().position(|g| g.channel == channel) {
            self.focus_group(d.unreads(), i);
        }
        let fold = !self.view_ui.collapsed.contains(channel);
        self.set_folded(channel, fold, tx);
    }

    /// Folds or opens a group, which is one block while it moves. Reduce Motion needs none.
    fn set_folded(&mut self, channel: &str, fold: bool, tx: &mut Tx) {
        let changed = if fold {
            self.view_ui.collapsed.insert(channel.to_string())
        } else {
            self.view_ui.collapsed.remove(channel)
        };
        if !changed || Motion::reduced() {
            return;
        }
        self.fold_flips(channel, tx);
    }
}
