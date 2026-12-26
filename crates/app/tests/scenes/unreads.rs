//! The Unreads view's scenes.

use super::shell::open_view;
use super::support::wait;
use rune::Runtime;
use rusty_slack::ui::State;

pub fn unreads_ready(s: &State) -> bool {
    s.view_state().view.as_ref().is_some_and(|d| {
        d.unreads().len() > 1
            && d.unreads()
                .iter()
                .all(|g| g.state == slack_core::ViewStatus::Ready)
    })
}

pub fn view_unreads(rt: &mut Runtime<State>) {
    open_view(rt, 'a', unreads_ready);
}

/// Mark all as read: "You're all caught up", with the toast and its Undo.
pub fn view_unreads_empty(rt: &mut Runtime<State>) {
    open_view(rt, 'a', unreads_ready);
    rt.click("unreads-mark-all");
    wait(rt, "all read", |s| {
        s.view_state()
            .view
            .as_ref()
            .is_some_and(|d| d.unreads().is_empty())
            && s.view_state().toast.is_some()
    });
}

/// Unreads under a filter.
pub fn view_unreads_filtered(rt: &mut Runtime<State>) {
    open_view(rt, 'a', unreads_ready);
    rt.click("unreads-filter");
    rt.frame(1.0 / 60.0);
    rt.click("unreads-filter-2");
    wait(rt, "direct messages", |s| {
        let d = s.view_state().view.as_ref();
        d.and_then(|d| d.unread_list())
            .is_some_and(|l| l.filter == slack_core::UnreadFilter::DirectMessages)
    });
}

/// The filter shows nothing while others are unread.
pub fn view_unreads_filtered_empty(rt: &mut Runtime<State>) {
    view_unreads_filtered(rt);
    rt.click("unreads-mark-all");
    wait(rt, "nothing under the filter", |s| {
        let d = s.view_state().view.as_ref();
        d.is_some_and(|d| d.unreads().is_empty()) && s.view_state().toast.is_some()
    });
}

fn unreads_menu(rt: &mut Runtime<State>, button: &str) {
    open_view(rt, 'a', unreads_ready);
    rt.click(button);
    rt.frame(1.0 / 60.0);
}

pub fn view_unreads_sort_menu(rt: &mut Runtime<State>) {
    unreads_menu(rt, "unreads-sort");
}

pub fn view_unreads_filter_menu(rt: &mut Runtime<State>) {
    unreads_menu(rt, "unreads-filter");
}
