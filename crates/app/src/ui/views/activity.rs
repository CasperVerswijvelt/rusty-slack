//! The Activity list in the sidebar column (D8, D21): filter tabs, then mentions, thread replies
//! and reactions, newest first, two lines each. Up and Down move the focused item, R toggles
//! read, C clears, Enter or a click opens it beside the list; the keys act while the composer is
//! empty and not focused. The list is virtual and asks for the next page when its end shows (once
//! per page).

use super::side::{self, Line};
use super::side_controls;
use super::side_hold::{ACTIVITY, fold_key};
use super::{State, footer_line, not_ready};
use crate::ui::{avatar, clickable::clickable, icons, reactions, theme::*};
use rune::{Color, El, GrowthSpec, Key, KeyEvent, Spring, TextStyle, Tx, col, el, icon, row, text};
use slack_core::{
    ActivityFilter, ActivityItem, ActivityKind, ActivityList, Command, SideEmpty, ViewData,
    ViewKind, emoji_ref, initial,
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

/// The filter tabs under the header, compact to fit the card: the shown one is underlined and
/// bold.
pub(super) fn tabs(shown: ActivityFilter, t: &Theme) -> El {
    let tabs = TABS.iter().map(|&(slug, label, filter)| {
        let selected = filter == shown;
        let ink = if selected {
            t.sidebar_text_unread
        } else {
            t.sidebar_text
        };
        let mut tab = col()
            .key(format!("activity-tab-{slug}"))
            .role("tab")
            .label(label)
            .h_full()
            .px(SIDE_TAB_PAD_X)
            .items_center()
            .child(
                row().grow(1.0).center().child(
                    text(label)
                        .font(TextStyle::new(
                            SIDE_TAB_FONT,
                            if selected { 700.0 } else { 400.0 },
                        ))
                        .color(ink),
                ),
            )
            .child(el().w_full().h(SIDE_TAB_UNDERLINE).fill(if selected {
                t.sidebar_text_unread
            } else {
                Color::TRANSPARENT
            }));
        // The shown tab is the current place: nothing to press, and not dimmed like a disabled
        // control (as the rail's selected item).
        if selected {
            return tab;
        }
        tab = clickable(
            tab,
            t.hover_sidebar,
            Some(move |s: &mut State| {
                s.open_view(ViewKind::Activity(filter));
            }),
        );
        tab
    });
    col()
        .w_full()
        .child(
            row()
                .key("activity-tabs")
                .w_full()
                .h(SIDE_TABS_H)
                .px(SIDE_ROW_PAD_X - SIDE_TAB_PAD_X)
                .children(tabs),
        )
        .child(
            el().w_full()
                .h(HAIRLINE)
                .fill(t.sidebar_text)
                .opacity(SIDEBAR_RULE_OPACITY),
        )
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
        .key("activity-rows")
        .w_full()
        .pt(z(4.0))
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            n,
            SIDE_ROW_TALL_H,
            move |s: &State, n| {
                let key =
                    s.activity_list()
                        .map(|l| match keys.get(n).and_then(|&i| l.items.get(i)) {
                            Some(it) => fold_key(ACTIVITY, &it.key),
                            None if l.offers_older() => "activity-older-row".to_string(),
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
                    None => footer_line("activity-more-line".into(), "Loading more", &t),
                }
            },
        );
    ("list", side::scroll("side-list").child(rows))
}

/// No item to draw: the Unreads switch first, else the kinds menu.
fn nothing(list: &ActivityList, filter: ActivityFilter, why: SideEmpty, t: &Theme) -> El {
    let older = list.offers_older().then(|| side_controls::older_row(t));
    let kinds = why == SideEmpty::Kinds;
    let line = match filter {
        _ if kinds => "Nothing of the chosen kinds",
        ActivityFilter::All => "No unread activity",
        ActivityFilter::Mentions => "No unread mentions",
        ActivityFilter::Threads => "No unread thread replies",
        ActivityFilter::Reactions => "No unread reactions",
    };
    let clear = move |s: &mut State| {
        if kinds {
            s.show_all_kinds();
        } else {
            s.set_side_unreads(false, false);
        }
    };
    side_controls::filtered(line.to_string(), "Show all activity", clear, older, t)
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
    side::line(
        Line {
            key: item_key(&item.key),
            label: item.title.clone(),
            face: face(s, item, t),
            lead: unread_dot(item, t),
            title,
            time: item.time_short.clone(),
            middle,
            preview: item.preview.clone(),
            badge: None,
            unread: item.unread,
            selected: false,
            focused,
        },
        move |s: &mut State| {
            s.side_hold.by_keys = false;
            s.focus_activity(&key);
            s.command(Command::OpenActivityItem { key: key.clone() });
        },
        t,
    )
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
                    .fill(t.accent_blue),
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

    /// Keys of the Activity list: Up and Down, R, C and Enter. None acts while a field has the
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
                let to = if ev.key == Key::Down {
                    (at + 1).min(rows.len() - 1)
                } else {
                    at.saturating_sub(1)
                };
                let target = list.items[rows[to]].key.clone();
                self.move_cursor(&target);
                // The row it left may go, which moves the places.
                self.release_side_hold(tx);
                self.focus_activity(&target);
                tx.scroll_into_view(fold_key(ACTIVITY, &target));
            }
            (Key::Enter, _) => {
                self.move_cursor(&key);
                self.command(Command::OpenActivityItem { key });
            }
            (_, "r") => {
                self.move_cursor(&key);
                self.command(Command::ActivityMarkRead { key, read: unread });
            }
            (_, "c") => {
                // The next item takes the focus.
                self.side_hold.by_keys = true;
                self.side_ui.focus_id = None;
                self.side_ui.focus_idx = at;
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
        if list.items.iter().any(|i| i.out_of_sight) {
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
