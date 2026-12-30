//! The app outliving its window: the Dock (taskbar, launcher) badge over every workspace, and what
//! closing the window does.

use crate::{RailBadge, Status, count_label};

/// What the app icon shows: the same numbers the rail tiles show, summed over every signed-in
/// workspace (the open one included).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DockBadge {
    #[default]
    None,
    /// Something not muted is unread, but nothing mentions you.
    Dot,
    /// Mentions, unread direct messages and due reminders over every workspace, muted
    /// conversations included (the rail's rule).
    Count(u32),
}

impl DockBadge {
    /// The badge text: the count (`99+` from 100 up), a dot, or nothing at zero.
    pub fn text(self) -> Option<String> {
        match self {
            DockBadge::None => None,
            DockBadge::Dot => Some("\u{2022}".into()),
            DockBadge::Count(n) => Some(count_label(n)),
        }
    }

    /// What a screen reader says for the badge.
    pub fn describe(self) -> String {
        match self {
            DockBadge::None => String::new(),
            DockBadge::Dot => "Unread messages".into(),
            DockBadge::Count(1) => "1 mention, direct message or reminder".into(),
            DockBadge::Count(n) => {
                format!("{} mentions, direct messages and reminders", count_label(n))
            }
        }
    }
}

/// The app badge over each workspace's rail badge and status. A workspace Slack signed out of, or
/// that has no session, counts nothing; a count wins over the dot.
pub fn dock_badge<'a>(workspaces: impl IntoIterator<Item = (RailBadge, &'a Status)>) -> DockBadge {
    let (mut unread, mut count) = (false, 0u32);
    for (badge, status) in workspaces {
        if matches!(status, Status::SignedOut { .. } | Status::NoSession) {
            continue;
        }
        unread |= badge.unread;
        count = count.saturating_add(badge.count());
    }
    match (count, unread) {
        (0, false) => DockBadge::None,
        (0, true) => DockBadge::Dot,
        (n, _) => DockBadge::Count(n),
    }
}

/// What the close button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseAction {
    /// The window closes, the app keeps running (connection, notifications, badge).
    KeepRunning,
    /// The app quits.
    Quit,
}

/// Closing a window keeps the app running while another one is open. After the last one it runs on
/// only with an account (the sign-in screen has nothing to keep alive) and a way back to the
/// window (`can_reopen`: the Dock on macOS, the tray elsewhere).
pub fn close_action(another_open: bool, has_account: bool, can_reopen: bool) -> CloseAction {
    if another_open || has_account && can_reopen {
        CloseAction::KeepRunning
    } else {
        CloseAction::Quit
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: Status = Status::Ready;
    const ENDED: Status = Status::SignedOut { by_user: false };

    fn b(unread: bool, mentions: u32) -> RailBadge {
        RailBadge {
            unread,
            mentions,
            reminders: 0,
        }
    }

    #[test]
    fn total_sums_every_workspace() {
        let got = dock_badge([(b(false, 3), &READY), (b(true, 4), &Status::Offline)]);
        assert_eq!(got, DockBadge::Count(7));
    }

    #[test]
    fn due_reminders_count_with_the_mentions() {
        let due = RailBadge {
            reminders: 2,
            ..RailBadge::default()
        };
        let got = dock_badge([(due, &READY), (b(false, 3), &READY), (due, &ENDED)]);
        assert_eq!(got, DockBadge::Count(5));
    }

    #[test]
    fn read_everywhere_shows_nothing() {
        assert_eq!(
            dock_badge([(b(false, 0), &READY), (b(false, 0), &READY)]),
            DockBadge::None
        );
        assert_eq!(dock_badge([]), DockBadge::None);
        assert_eq!(DockBadge::None.text(), None);
    }

    #[test]
    fn plain_unread_is_a_dot_and_a_count_wins() {
        assert_eq!(dock_badge([(b(true, 0), &READY)]), DockBadge::Dot);
        assert_eq!(
            dock_badge([(b(true, 0), &READY), (b(true, 2), &READY)]),
            DockBadge::Count(2)
        );
    }

    #[test]
    fn a_signed_out_workspace_counts_nothing() {
        let got = dock_badge([
            (b(true, 5), &ENDED),
            (b(true, 1), &Status::NoSession),
            (b(false, 2), &READY),
        ]);
        assert_eq!(got, DockBadge::Count(2));
        assert_eq!(dock_badge([(b(true, 5), &ENDED)]), DockBadge::None);
    }

    #[test]
    fn text_caps_like_the_rail() {
        assert_eq!(DockBadge::Count(7).text().as_deref(), Some("7"));
        assert_eq!(DockBadge::Count(100).text().as_deref(), Some("99+"));
        assert_eq!(DockBadge::Dot.text().as_deref(), Some("\u{2022}"));
    }

    #[test]
    fn closing_keeps_running_only_with_an_account_and_a_way_back() {
        let last = |account, reopen| close_action(false, account, reopen);
        assert_eq!(last(true, true), CloseAction::KeepRunning);
        assert_eq!(last(false, true), CloseAction::Quit);
        assert_eq!(last(true, false), CloseAction::Quit);
        assert_eq!(last(false, false), CloseAction::Quit);
        assert_eq!(close_action(true, true, false), CloseAction::KeepRunning);
    }
}
