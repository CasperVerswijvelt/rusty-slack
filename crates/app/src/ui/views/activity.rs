//! The Activity list in the sidebar column (D8, D21): filter tabs, then mentions, thread replies
//! and reactions, newest first, two lines each. Up and Down move the focused item, R toggles
//! read, C clears, Enter or a click opens it beside the list; the keys act while the composer is
//! empty and not focused. The list is virtual and asks for the next page when its end shows (once
//! per page).

use super::side::{self, Line};
use super::side_controls;
use super::side_hold::{ACTIVITY, ACTIVITY_ROWS, fold_key};
use super::{State, footer_line, not_ready};
use crate::ui::{avatar, icons, reactions, sidebar::opens_on, theme::*};
use rune::{El, GrowthSpec, Key, KeyEvent, Spring, TextStyle, Tx, col, el, icon, text};
use slack_core::{
    ActivityFilter, ActivityItem, ActivityKind, ActivityList, Command, SideChoice, SideEmpty,
    ViewData, ViewKind, emoji_ref, initial,
};
use std::borrow::Cow;

const TABS: [(&str, &str, ActivityFilter); 4] = [
    ("all", "All", ActivityFilter::All),
    ("mentions", "Mentions", ActivityFilter::Mentions),
    ("threads", "Threads", ActivityFilter::Threads),
    ("reactions", "Reactions", ActivityFilter::Reactions),
];

fn item_key(key: &str) -> String {
    format!("activity-item-{key}")
}

/// The filter tabs under the header.
pub(super) fn tabs(shown: ActivityFilter, t: &Theme) -> El {
    let tabs = TABS.map(|(slug, label, f)| (slug, label, ViewKind::Activity(f)));
    side::tabs("activity", &tabs, ViewKind::Activity(shown), t)
}

/// The list and its id: another id fades through.
pub(super) fn body(s: &State, data: &ViewData, t: &Theme) -> (&'static str, El) {
    let ViewKind::Activity(filter) = data.kind else {
        return side::not_listed(Some(&data.state), "", data.kind, t);
    };
    let Some(list) = data.activity().filter(|l| !l.items.is_empty()) else {
        return side::not_listed(not_ready(data), empty_line(filter), data.kind, t);
    };
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    let visible = s.side_drawn(ACTIVITY, |keep| list.visible(keep));
    if let Some(why) = visible.empty {
        // The core is paging for items the filters leave in.
        if list.loading_more {
            return ("loading", side::loading(&t));
        }
        return ("list", nothing(list, filter, why, &t));
    }
    let shown: std::rc::Rc<[usize]> = visible.rows.into();
    let keys = shown.clone();
    let cursor = s.side_ui.keyed.then(|| s.focused_key()).flatten();
    // The items, then a line while the next page loads or a row that asks for it.
    let n = shown.len() + usize::from(list.loading_more || list.offers_older());
    let rows = col()
        .key(ACTIVITY_ROWS)
        .w_full()
        .pt(z(4.0))
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        // A new row at the top shows; further down the rows in sight hold.
        .scroll_anchor_off_top()
        .virtual_rows(
            n,
            SIDE_ROW_TALL_H,
            move |s: &State, n| {
                let key =
                    s.activity_list()
                        .map(|l| match keys.get(n).and_then(|&i| l.items.get(i)) {
                            Some(it) => fold_key(ACTIVITY, &it.key),
                            None if l.offers_older() => "activity-older".to_string(),
                            None => "activity-more".to_string(),
                        });
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, n| {
                let Some(list) = s.activity_list() else {
                    return el();
                };
                match shown.get(n).and_then(|&i| list.items.get(i)) {
                    Some(item) => {
                        let focused = cursor.as_ref() == Some(&item.key);
                        let row = line(s, item, focused, &t);
                        s.side_fold(ACTIVITY, &item.key, item.out_of_sight, row)
                    }
                    None if list.offers_older() => side_controls::older_row(&t),
                    None => {
                        let t = t.for_sidebar();
                        footer_line("activity-more-line".into(), "Loading more…", &t)
                    }
                }
            },
        );
    let shows = (filter, list.unreads, list.kinds, list.vip_only);
    let list = side::scroll("Activity").child(rows);
    let list = crate::ui::places::keep_view(s, list, ACTIVITY_ROWS, shows);
    ("list", crate::ui::places::tabbed(list, filter))
}

/// No item to draw: the Unreads switch first, else the kinds menu.
fn nothing(list: &ActivityList, filter: ActivityFilter, why: SideEmpty, t: &Theme) -> El {
    let older = list.offers_older().then(|| side_controls::older_row(t));
    let kinds = why == SideEmpty::Kinds;
    let line = match filter {
        _ if kinds => "Nothing of the chosen kinds",
        _ if why == SideEmpty::UnreadsOfKinds => "No unread activity of the chosen kinds",
        _ if why == SideEmpty::Vips => "No activity from your VIPs",
        _ if why == SideEmpty::UnreadsOfVips => "No unread activity from your VIPs",
        ActivityFilter::All => "No unread activity",
        ActivityFilter::Mentions => "No unread mentions",
        ActivityFilter::Threads => "No unread thread replies",
        ActivityFilter::Reactions => "No unread reactions",
    };
    let vips = why == SideEmpty::Vips;
    let clear = move |s: &mut State| {
        if vips {
            let everyone = SideChoice::ActivityVipOnly(false);
            s.command(Command::SetSideChoice(everyone));
        } else if kinds {
            s.show_all_kinds();
        } else {
            s.set_side_unreads(false, false);
        }
    };
    let button = if kinds {
        "Show all kinds"
    } else if vips {
        "Show everyone"
    } else {
        "Show read activity too"
    };
    side_controls::filtered(line.to_string(), button, clear, older, t)
}

fn empty_line(filter: ActivityFilter) -> &'static str {
    match filter {
        ActivityFilter::All => "No activity yet",
        ActivityFilter::Mentions => "No mentions yet",
        ActivityFilter::Threads => "No thread replies yet",
        ActivityFilter::Reactions => "No reactions yet",
    }
}

/// One item: the unread dot, the actor's avatar, who (or how many replies) and the time, the rest
/// of the headline, then the message.
fn line(s: &State, item: &ActivityItem, focused: bool, t: &Theme) -> El {
    let (ink, soft) = side::inks(item.unread, false, t);
    let h = item.headline();
    let title = text(h.name).font(side::title_font(item.unread)).color(ink);
    let words = |w: String| {
        text(w)
            .font(TextStyle::new(SECONDARY_FONT, 400.0))
            .color(soft)
    };
    let middle = match &item.reaction {
        Some(name) if item.kind == ActivityKind::Reaction => vec![
            words(h.before),
            reactions::emoji(&emoji_ref(name), SECONDARY_FONT, ink),
            words(h.after),
        ],
        _ => {
            let rest = [h.before, h.after]
                .into_iter()
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            vec![words(rest)]
        }
    };
    let key = item.key.clone();
    let open = s.is_opened(&item.key, &item.channel);
    let row = side::line(
        Line {
            key: item_key(&item.key),
            label: item.a11y_label(),
            face: face(s, item, t),
            lead: unread_dot(item, t),
            title,
            mark: None,
            time: item.time_short.clone(),
            full_time: item.full_time.clone(),
            middle,
            preview: item.preview.clone(),
            badge: None,
            unread: item.unread,
            selected: false,
            open,
            focused,
            reader: focused && !s.frame.real_focus,
        },
        move |s: &mut State| {
            s.side_hold.by_keys = false;
            s.row_opened(&key);
            s.focus_activity(&key);
            s.command(Command::OpenActivityItem { key: key.clone() });
        },
        t,
    );
    // A row the focus reaches takes the cursor, so R and C act on it.
    let key = item.key.clone();
    let row = row.on_focus_change(move |s: &mut State, focused, tx| {
        if focused && tx.focus_visible() {
            s.move_cursor(&key);
            // The row it left may go, which moves the places.
            s.release_side_hold(tx);
            s.focus_activity(&key);
        } else {
            tx.live_only();
        }
    });
    if open { opens_on(s, row) } else { row }
}

/// The actor's avatar. A thread has no one actor: the latest replier's avatar, else a thread
/// icon. Never an initial taken from the headline text.
fn face(s: &State, item: &ActivityItem, t: &Theme) -> El {
    let size = SIDE_AVATAR;
    if item.kind == ActivityKind::Thread && item.actor_avatar.is_none() {
        return el()
            .size(size, size)
            .radius(SIDE_AVATAR_RADIUS)
            .fill(t.badge_bg)
            .center()
            .child(icon(&icons::THREADS, size * 0.5).color(t.badge_text));
    }
    avatar::tile(
        s,
        item.actor_avatar.as_ref(),
        initial(&item.actor_name),
        size,
        SIDE_AVATAR_RADIUS,
        BODY_FONT,
        (t.badge_text, t.badge_bg),
    )
}

/// The dot of an unread item, in the row's left inset and centred on the row, so the avatar
/// starts where it does in the DMs list.
fn unread_dot(item: &ActivityItem, t: &Theme) -> Option<El> {
    item.unread.then(|| {
        col()
            .pin(Some(SIDE_ROW_PAD_X - SIDE_DOT), Some(0.0), None, Some(0.0))
            .w(SIDE_DOT)
            .center()
            .child(
                el().key(format!("activity-unread-{}", item.key))
                    .size(SIDE_DOT, SIDE_DOT)
                    .radius(SIDE_DOT / 2.0)
                    .fill(t.sidebar_mark()),
            )
    })
}

impl State {
    /// The shown Activity list.
    pub(super) fn activity_list(&self) -> Option<&ActivityList> {
        self.view.side.as_ref().and_then(|d| d.activity())
    }

    /// The items the cursor moves over, as indices: those in sight and those held.
    fn cursor_rows(&self, list: &ActivityList) -> Vec<usize> {
        list.visible(&self.side_hold.held).rows
    }

    /// The focused item's place in `rows`: by its key while it is there, else the one now at its
    /// place.
    fn focused_item(&self, list: &ActivityList, rows: &[usize]) -> Option<usize> {
        let at = self
            .side_ui
            .focus_id
            .as_ref()
            .and_then(|id| rows.iter().position(|&i| list.items[i].key == *id))
            .unwrap_or(self.side_ui.focus_idx);
        (!rows.is_empty()).then(|| at.min(rows.len() - 1))
    }

    fn focused_key(&self) -> Option<String> {
        let list = self.activity_list()?;
        let rows = self.cursor_rows(list);
        let at = self.focused_item(list, &rows)?;
        Some(list.items[rows[at]].key.clone())
    }

    /// The item a key moved the cursor to, which holds its row.
    pub(super) fn cursor_key(&self) -> Option<String> {
        (self.side_ui.keyed && self.side_hold.by_keys)
            .then(|| self.focused_key())
            .flatten()
    }

    fn focus_activity(&mut self, key: &str) {
        let Some(list) = self.activity_list() else {
            return;
        };
        let rows = self.cursor_rows(list);
        let Some(at) = rows.iter().position(|&i| list.items[i].key == key) else {
            return;
        };
        self.side_ui.focus_id = Some(key.to_string());
        self.side_ui.focus_idx = at;
    }

    /// Keys of the Activity list: Up and Down, R, C (or X) and Enter. None acts while a field has the
    /// focus (`view_key` checks the search field and the composer, this the thread pane's).
    pub(super) fn activity_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.typing_in_thread() {
            return false;
        }
        let Some(list) = self.activity_list() else {
            return false;
        };
        let rows = self.cursor_rows(list);
        let Some(at) = self.focused_item(list, &rows) else {
            return false;
        };
        let item = &list.items[rows[at]];
        let (key, unread) = (item.key.clone(), item.unread);
        let letter = match &ev.key {
            Key::Text(t) => t.to_lowercase(),
            _ => String::new(),
        };
        match (&ev.key, letter.as_str()) {
            (Key::Up | Key::Down, _) => {
                let down = ev.key == Key::Down;
                let to = super::step(self.side_ui.keyed, down, at, rows.len());
                let target = list.items[rows[to]].key.clone();
                self.move_cursor(&target);
                // The row it left may go, which moves the places.
                self.release_side_hold(tx);
                self.focus_activity(&target);
                tx.blur();
                tx.scroll_into_view(fold_key(ACTIVITY, &target));
            }
            (Key::Enter, _) => {
                self.move_cursor(&key);
                self.row_opened(&key);
                self.command(Command::OpenActivityItem { key });
            }
            (_, "r") => {
                self.move_cursor(&key);
                self.command(Command::ActivityMarkRead { key, read: unread });
            }
            (_, "c" | "x") => {
                // The next item takes the focus.
                self.side_hold.by_keys = true;
                self.side_ui.focus_id = None;
                self.side_ui.focus_idx = at;
                // The row under the real focus goes: the cursor stands for it.
                tx.blur();
                self.command(Command::ActivityClear { key });
            }
            _ => return false,
        }
        true
    }

    /// A key puts the cursor on item `key`.
    fn move_cursor(&mut self, key: &str) {
        self.side_ui.keyed = true;
        self.side_hold.by_keys = true;
        self.focus_activity(key);
    }

    /// Asks for the next Activity page when the end shows and one is waiting: once per page.
    pub(super) fn activity_page_if_needed(&mut self) {
        let Some(list) = self.activity_list() else {
            return;
        };
        let items = list.items.len();
        // While a filter hides items the older pages are the core's to load.
        if list.filtered() {
            return;
        }
        if self.side_ui.at_end
            && list.has_more
            && !list.loading_more
            && self.side_ui.asked != Some(items)
        {
            self.side_ui.asked = Some(items);
            self.command(Command::LoadMoreActivity);
        }
    }
}
