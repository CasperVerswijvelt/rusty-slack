//! The Activity view (D8): filter tabs, then mentions, thread replies and reactions, newest first.
//! Up and Down move the focused item, R toggles read, C clears, Enter or a click opens it. The
//! list is virtual and asks for the next page when its end shows (once per page).

use super::{State, error_line, footer_line, loading, message_line, not_ready};
use crate::ui::{avatar, clickable::clickable, icons, messages, reactions, theme::*};
use rune::{
    Color, El, GrowthSpec, Key, KeyEvent, Spring, TextStyle, Tx, col, el, icon, row, spacer, text,
};
use slack_core::{
    ActivityFilter, ActivityItem, ActivityKind, ActivityList, Command, ViewData, ViewKind,
    ViewStatus, emoji_ref, initial,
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

/// The filter tabs under the header: the shown one is underlined and bold.
pub(super) fn tabs(shown: ActivityFilter, t: &Theme) -> El {
    let tabs = TABS.iter().map(|&(slug, label, filter)| {
        let selected = filter == shown;
        let tab = col()
            .key(format!("activity-tab-{slug}"))
            .role("tab")
            .label(label)
            .h_full()
            .px(VIEW_TAB_PAD_X)
            .items_center()
            .child(
                row().grow(1.0).center().child(
                    text(label)
                        .font(TextStyle::new(
                            SECONDARY_FONT + z(1.5),
                            if selected { 700.0 } else { 400.0 },
                        ))
                        .color(if selected {
                            t.text_strong
                        } else {
                            t.text_secondary
                        }),
                ),
            )
            .child(el().w_full().h(VIEW_TAB_UNDERLINE).fill(if selected {
                t.accent_blue
            } else {
                Color::TRANSPARENT
            }));
        // The shown tab is the current place: nothing to press.
        let hover = if selected {
            Color::TRANSPARENT
        } else {
            t.row_hover
        };
        clickable(
            tab,
            hover,
            (!selected).then_some(move |s: &mut State| {
                s.open_view(ViewKind::Activity(filter));
            }),
        )
    });
    // The header's one divider sits under these.
    row()
        .key("activity-tabs")
        .w_full()
        .h(VIEW_TABS_H)
        .pl(CHANNEL_TITLE_INSET - VIEW_TAB_PAD_X)
        .children(tabs)
}

/// The view's content and its id: another id fades through.
pub(super) fn body(data: &ViewData, t: &Theme) -> (&'static str, El) {
    let ViewKind::Activity(filter) = data.kind else {
        return ("loading", loading(t));
    };
    let Some(list) = data.activity().filter(|l| !l.items.is_empty()) else {
        return match not_ready(data) {
            Some(ViewStatus::Error(msg)) => ("error", error_line("view-error", msg, data.kind, t)),
            Some(_) => ("loading", loading(t)),
            None => ("empty", message_line("view-empty", empty_line(filter), t)),
        };
    };
    let t = *t;
    let growth = GrowthSpec {
        spring: Spring::NONE,
        ..GrowthSpec::default()
    };
    // The items, then a line while the next page loads.
    let n = list.items.len() + usize::from(list.loading_more);
    let rows = col()
        .key("activity-rows")
        .w_full()
        .pb(LIST_BOTTOM_PAD)
        .growth(growth)
        .virtual_rows(
            n,
            VIEW_ACTIVITY_EST,
            |s: &State, i| {
                let key = s.activity_list().map(|l| match l.items.get(i) {
                    Some(it) => item_key(&it.key),
                    None => "activity-more".to_string(),
                });
                Cow::Owned(key.unwrap_or_default())
            },
            move |s: &State, i| {
                let Some(list) = s.activity_list() else {
                    return el();
                };
                match list.items.get(i) {
                    Some(item) => card(
                        s,
                        item,
                        s.view_ui.keyed && s.focused_item(list) == Some(i),
                        &t,
                    ),
                    None => footer_line("activity-more-line".into(), "Loading more", &t),
                }
            },
        );
    ("list", super::list_scroll("view-list").child(rows))
}

fn empty_line(filter: ActivityFilter) -> &'static str {
    match filter {
        ActivityFilter::All => "No activity yet",
        ActivityFilter::Mentions => "No mentions yet",
        ActivityFilter::Threads => "No thread replies yet",
        ActivityFilter::Reactions => "No reactions yet",
    }
}

/// One item: an unread dot, the headline with the actor's avatar and the time, then the message.
fn card(s: &State, item: &ActivityItem, focused: bool, t: &Theme) -> El {
    let weight = if item.unread { 700.0 } else { 400.0 };
    let ink = if item.unread {
        t.text_strong
    } else {
        t.text_secondary
    };
    let words = |w: String| {
        text(w)
            .font(TextStyle::new(SECONDARY_FONT + z(1.5), weight))
            .color(ink)
    };
    let h = item.headline();
    let face = headline_face(s, item, t);
    let mut head = row()
        .w_full()
        .h(VIEW_ACTIVITY_HEAD_H)
        .pr(GUTTER)
        .gap(z(5.0))
        .center_y()
        .child(
            row()
                .w(GUTTER + VIEW_ACTIVITY_DOT)
                .pl(z(2.0))
                .child(unread_dot(item, t)),
        )
        .children(face)
        .child(
            text(h.name)
                .font(TextStyle::new(SECONDARY_FONT + z(1.5), 700.0))
                .color(t.text_strong),
        )
        .child(words(h.before));
    if item.kind == ActivityKind::Reaction
        && let Some(name) = &item.reaction
    {
        head = head.child(reactions::emoji(&emoji_ref(name), BODY_FONT, t.text_strong));
    }
    if !h.after.is_empty() {
        head = head.child(words(h.after));
    }
    head = head.child(spacer()).child(
        text(item.time_label.clone())
            .font(TextStyle::new(TIMESTAMP_FONT, 400.0))
            .color(t.text_tertiary),
    );
    let body = match &item.message {
        Some(m) => messages::view_message(s, m, t),
        None => row().w_full().pl(GUTTER).pb(z(8.0)).child(
            text("Message not available")
                .font(TextStyle::new(SECONDARY_FONT, 400.0))
                .color(t.text_tertiary),
        ),
    };
    let key = item.key.clone();
    let card = col()
        .key(item_key(&item.key))
        .role("button")
        .w_full()
        .pt(z(4.0))
        .child(head)
        .child(body);
    let card = if focused {
        card.fill(t.row_hover)
    } else {
        card
    };
    col()
        .w_full()
        .child(
            clickable(
                card,
                if focused {
                    Color::TRANSPARENT
                } else {
                    t.row_hover
                },
                Some(move |s: &mut State| {
                    s.focus_activity(&key);
                    s.command(Command::OpenActivityItem { key: key.clone() });
                }),
            )
            .w_full(),
        )
        .child(el().w_full().h(HAIRLINE).fill(t.divider))
}

/// The actor's avatar before the headline, unless the message row below shows that person's
/// avatar already. A thread has no one actor in its headline: the latest replier's avatar, else a
/// thread icon. Never an initial taken from the headline text.
fn headline_face(s: &State, item: &ActivityItem, t: &Theme) -> Option<El> {
    let message_shows_actor =
        item.kind != ActivityKind::Reaction && item.message.as_ref().is_some_and(|m| m.show_header);
    if message_shows_actor {
        return None;
    }
    let size = VIEW_ACTIVITY_AVATAR;
    if item.kind == ActivityKind::Thread && item.actor_avatar.is_none() {
        return Some(
            el().size(size, size)
                .radius(z(4.0))
                .fill(t.badge_bg)
                .center()
                .child(icon(&icons::THREADS, size * 0.6).color(t.badge_text)),
        );
    }
    Some(avatar::tile(
        s,
        item.actor_avatar.as_ref(),
        initial(&item.actor_name),
        size,
        z(4.0),
        z(9.0),
        (t.badge_text, t.badge_bg),
    ))
}

/// The blue dot of an unread item; an empty box keeps read items aligned.
fn unread_dot(item: &ActivityItem, t: &Theme) -> El {
    let dot = el().size(VIEW_ACTIVITY_DOT, VIEW_ACTIVITY_DOT);
    if item.unread {
        dot.key(format!("activity-unread-{}", item.key))
            .radius(VIEW_ACTIVITY_DOT / 2.0)
            .fill(t.accent_blue)
    } else {
        dot
    }
}

impl State {
    /// The shown Activity list.
    fn activity_list(&self) -> Option<&ActivityList> {
        self.view.view.as_ref().and_then(|d| d.activity())
    }

    /// The focused item: its key while it is there, else the one now at its index.
    fn focused_item(&self, list: &ActivityList) -> Option<usize> {
        let at = self
            .view_ui
            .focus_id
            .as_ref()
            .and_then(|id| list.items.iter().position(|i| i.key == *id))
            .unwrap_or(self.view_ui.focus_idx);
        (!list.items.is_empty()).then(|| at.min(list.items.len() - 1))
    }

    fn focus_activity(&mut self, key: &str) {
        let Some(i) = self
            .activity_list()
            .and_then(|l| l.items.iter().position(|i| i.key == key))
        else {
            return;
        };
        self.view_ui.focus_id = Some(key.to_string());
        self.view_ui.focus_idx = i;
    }

    /// Keys of the Activity view: Up and Down, R, C and Enter. None acts while a field has the
    /// focus (`view_key` checks the search field, this the thread pane's composer).
    pub(super) fn activity_key(&mut self, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if self.typing_in_thread() {
            return false;
        }
        let Some(list) = self.activity_list() else {
            return false;
        };
        let Some(at) = self.focused_item(list) else {
            return false;
        };
        let (key, unread, last) = (
            list.items[at].key.clone(),
            list.items[at].unread,
            list.items.len() - 1,
        );
        let letter = match &ev.key {
            Key::Text(t) => t.to_lowercase(),
            _ => String::new(),
        };
        match (&ev.key, letter.as_str()) {
            (Key::Up | Key::Down, _) => {
                let to = if ev.key == Key::Down {
                    (at + 1).min(last)
                } else {
                    at.saturating_sub(1)
                };
                let target = self.activity_list().map(|l| l.items[to].key.clone());
                if let Some(target) = target {
                    self.focus_activity(&target);
                    tx.scroll_into_view(item_key(&target));
                }
            }
            (Key::Enter, _) => self.command(Command::OpenActivityItem { key }),
            (_, "r") => self.command(Command::ActivityMarkRead { key, read: unread }),
            (_, "c") => {
                // The next item takes the focus.
                self.view_ui.focus_id = None;
                self.view_ui.focus_idx = at;
                self.command(Command::ActivityClear { key });
            }
            _ => return false,
        }
        true
    }

    /// Asks for the next Activity page when the end shows and one is waiting: once per page.
    pub(super) fn activity_page_if_needed(&mut self) {
        let Some(list) = self.activity_list() else {
            return;
        };
        let items = list.items.len();
        if self.view_ui.at_end
            && list.has_more
            && !list.loading_more
            && self.view_ui.asked != Some(items)
        {
            self.view_ui.asked = Some(items);
            self.command(Command::LoadMoreActivity);
        }
    }
}
