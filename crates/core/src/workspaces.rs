//! Moving between signed-in workspaces on the rail.

use crate::{RailBadge, Status};

/// A rail key: Cmd+1..9 (`Number`, 1-based), Ctrl+Tab (`Next`), Ctrl+Shift+Tab (`Prev`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailKey {
    Number(u8),
    Next,
    Prev,
}

/// The workspace index `key` selects from `current` among `count`. `None` when it selects
/// nothing: no workspace, a number past the last, or Next and Prev with a single workspace.
pub fn rail_target(current: usize, count: usize, key: RailKey) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let current = current.min(last);
    match key {
        RailKey::Number(n) => (1..=count)
            .contains(&usize::from(n))
            .then(|| usize::from(n) - 1),
        _ if count == 1 => None,
        RailKey::Next => Some((current + 1) % count),
        RailKey::Prev => Some((current + last) % count),
    }
}

/// The active index after workspace `removed` left the rail, `len` workspaces being left. One
/// before the active shifts it down; the active one passing on makes the one now at its index
/// (else the last) active.
pub fn active_after_remove(active: usize, removed: usize, len: usize) -> usize {
    if removed < active {
        active - 1
    } else if removed == active {
        removed.min(len.saturating_sub(1))
    } else {
        active
    }
}

/// The address a workspace menu shows: the url without scheme and trailing slash.
pub(crate) fn url_host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    rest.trim_end_matches('/').to_string()
}

/// The text of a rail count badge: the number, `99+` from 100 up.
pub fn count_label(n: u32) -> String {
    if n > 99 { "99+".into() } else { n.to_string() }
}

/// What the rail does with the workspaces' statuses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RailPolicy {
    /// Indices to take off the rail, ascending: a workspace without a saved session while another
    /// remains, and every one the user signed out of.
    pub remove: Vec<usize>,
    /// The sign-in screen shows: no workspace is left, or the only one has no session.
    pub show_signin: bool,
}

/// Decides from each workspace's `statuses` which go and
/// whether the sign-in screen takes over. `show_signin` is judged on what remains.
pub fn rail_policy(statuses: &[Status]) -> RailPolicy {
    let mut remaining = statuses.len();
    let mut remove = Vec::new();
    for (i, s) in statuses.iter().enumerate() {
        let drop = match s {
            Status::SignedOut { by_user: true } => true,
            Status::NoSession => remaining > 1,
            _ => false,
        };
        if drop {
            remove.push(i);
            remaining -= 1;
        }
    }
    let kept: Vec<&Status> = statuses
        .iter()
        .enumerate()
        .filter(|(i, _)| !remove.contains(i))
        .map(|(_, s)| s)
        .collect();
    let show_signin = match kept.as_slice() {
        [] => true,
        [only] => matches!(only, Status::SignedOut { .. } | Status::NoSession),
        _ => false,
    };
    RailPolicy {
        remove,
        show_signin,
    }
}

/// How many of `statuses` are signed in: the count that decides whether a notification names its
/// workspace.
pub fn signed_in_count(statuses: &[Status]) -> usize {
    statuses
        .iter()
        .filter(|s| !matches!(s, Status::SignedOut { .. } | Status::NoSession))
        .count()
}

/// What a tile shows: the open workspace's tile shows nothing, its sidebar has it all.
pub fn tile_badge(badge: RailBadge, active: bool) -> RailBadge {
    if active { RailBadge::default() } else { badge }
}

/// The dot on the app's tray icon, over all workspaces.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AppDot {
    #[default]
    None,
    /// Unread messages, none of them a mention.
    Unread,
    /// Mentions or direct messages.
    Mentions,
}

pub fn app_dot(badges: impl IntoIterator<Item = RailBadge>) -> AppDot {
    badges.into_iter().fold(AppDot::None, |dot, b| {
        if b.mentions > 0 || dot == AppDot::Mentions {
            AppDot::Mentions
        } else if b.unread {
            AppDot::Unread
        } else {
            dot
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENDED: Status = Status::SignedOut { by_user: false };
    const LEFT: Status = Status::SignedOut { by_user: true };

    #[test]
    fn active_after_remove_follows_the_rail() {
        assert_eq!(active_after_remove(2, 0, 3), 1, "before the active");
        assert_eq!(active_after_remove(1, 2, 3), 1, "after the active");
        assert_eq!(active_after_remove(1, 1, 3), 1, "active takes the next");
        assert_eq!(
            active_after_remove(2, 2, 2),
            1,
            "last active takes the last"
        );
        assert_eq!(active_after_remove(0, 0, 0), 0, "none left");
    }

    #[test]
    fn signed_in_count_skips_signed_out_tiles() {
        assert_eq!(
            signed_in_count(&[Status::Ready, ENDED, Status::NoSession]),
            1
        );
        assert_eq!(signed_in_count(&[Status::Ready, Status::Offline, LEFT]), 2);
        assert_eq!(signed_in_count(&[]), 0);
    }

    #[test]
    fn policy_with_no_workspace_shows_signin() {
        let p = rail_policy(&[]);
        assert!(p.show_signin && p.remove.is_empty());
    }

    #[test]
    fn policy_with_one_workspace() {
        let p = rail_policy(&[Status::Ready]);
        assert!(!p.show_signin && p.remove.is_empty());
        // Slack ended the only session, or none is saved: the sign-in screen, the tile stays.
        for s in [ENDED, Status::NoSession] {
            let p = rail_policy(&[s]);
            assert!(p.show_signin && p.remove.is_empty());
        }
        // The user signed out of it: it goes, then the sign-in screen shows.
        let p = rail_policy(&[LEFT]);
        assert!(p.show_signin);
        assert_eq!(p.remove, vec![0]);
    }

    #[test]
    fn policy_with_many_workspaces() {
        let p = rail_policy(&[Status::Ready, ENDED, Status::Offline]);
        assert!(!p.show_signin && p.remove.is_empty());
        let p = rail_policy(&[Status::NoSession, Status::Ready, LEFT]);
        assert_eq!(p.remove, vec![0, 2]);
        assert!(!p.show_signin);
        // Only sessionless workspaces: the last one stays.
        let p = rail_policy(&[Status::NoSession, Status::NoSession]);
        assert_eq!(p.remove, vec![0]);
        assert!(p.show_signin);
        // Everything signed out by the user: all go.
        let p = rail_policy(&[LEFT, LEFT]);
        assert_eq!(p.remove, vec![0, 1]);
        assert!(p.show_signin);
    }

    #[test]
    fn the_active_tile_shows_no_badge() {
        let b = RailBadge {
            unread: true,
            mentions: 4,
        };
        assert_eq!(tile_badge(b, true), RailBadge::default());
        assert_eq!(tile_badge(b, false), b);
    }

    #[test]
    fn url_host_drops_scheme_and_slash() {
        assert_eq!(url_host("https://acme.slack.com/"), "acme.slack.com");
        assert_eq!(url_host("https://acme.slack.com"), "acme.slack.com");
        assert_eq!(url_host(""), "");
    }

    #[test]
    fn count_label_caps_at_99() {
        assert_eq!(count_label(7), "7");
        assert_eq!(count_label(99), "99");
        assert_eq!(count_label(100), "99+");
    }

    #[test]
    fn rail_target_numbers_and_wrap() {
        use RailKey::*;
        assert_eq!(rail_target(0, 3, Number(1)), Some(0));
        assert_eq!(rail_target(0, 3, Number(3)), Some(2));
        assert_eq!(rail_target(0, 3, Number(4)), None);
        assert_eq!(rail_target(0, 3, Number(0)), None);
        assert_eq!(rail_target(0, 0, Number(1)), None);
        assert_eq!(rail_target(0, 0, Next), None);
        assert_eq!(rail_target(0, 3, Next), Some(1));
        assert_eq!(rail_target(2, 3, Next), Some(0));
        assert_eq!(rail_target(0, 3, Prev), Some(2));
        assert_eq!(rail_target(2, 3, Prev), Some(1));
        assert_eq!(rail_target(0, 1, Next), None);
        assert_eq!(rail_target(0, 1, Prev), None);
        assert_eq!(rail_target(0, 1, Number(1)), Some(0));
        // A stale current past the end still lands inside.
        assert_eq!(rail_target(5, 3, Next), Some(0));
    }

    #[test]
    fn app_dot_takes_the_strongest_badge() {
        let b = |unread, mentions| RailBadge { unread, mentions };
        assert_eq!(app_dot([]), AppDot::None);
        assert_eq!(app_dot([b(true, 0), b(false, 0)]), AppDot::Unread);
        assert_eq!(app_dot([b(true, 2), b(true, 0)]), AppDot::Mentions);
    }
}
