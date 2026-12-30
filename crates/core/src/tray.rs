//! The tray (menu bar) icon: which glyph it shows and what its menu holds. The app only maps
//! this to the system's tray.

use crate::{DockBadge, PauseFor, PauseOption};
use std::time::Duration;

/// How long a tray that went away gets to come back (Linux: the panel restarting) before a closed
/// window is opened.
pub const TRAY_HOST_GRACE: Duration = Duration::from_secs(5);

/// Which grace timer still counts. Each loss of the tray starts its own full grace; a return or a
/// newer loss voids the older ones.
#[derive(Debug, Default)]
pub struct TrayGrace(u64);

impl TrayGrace {
    /// The tray went: the ticket for the timer that starts now.
    pub fn lost(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    /// The tray came back.
    pub fn returned(&mut self) {
        self.0 += 1;
    }

    /// Whether the timer holding `ticket` still has a say.
    pub fn holds(&self, ticket: u64) -> bool {
        self.0 == ticket
    }
}

/// The three looks of the icon (`DockBadge`: nothing, a dot, a mention count).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayGlyph {
    Plain,
    /// Something not muted is unread.
    Unread,
    /// Mentions or unread direct messages: a stronger dot, as a number does not read at icon size.
    Mentions,
}

/// What a menu pick does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Open,
    Pause(PauseFor),
    /// Opens the window on the pause date and time modal.
    PauseCustom,
    Resume,
    /// Opens the window on the status dialog.
    SetStatus,
    /// Opens the window on Preferences.
    Preferences,
    Quit,
}

impl TrayCommand {
    /// The pick needs the window: it comes back first.
    pub fn shows_window(self) -> bool {
        matches!(
            self,
            Self::Open | Self::PauseCustom | Self::SetStatus | Self::Preferences
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayEntry {
    Item {
        cmd: TrayCommand,
        label: String,
        enabled: bool,
    },
    Submenu {
        label: String,
        enabled: bool,
        items: Vec<(TrayCommand, String)>,
    },
    Separator,
}

/// Everything the tray shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayView {
    pub glyph: TrayGlyph,
    /// The number to draw beside the icon where the system has room for text (macOS).
    pub count: Option<String>,
    pub tooltip: String,
    pub entries: Vec<TrayEntry>,
}

/// What the tray depends on.
pub struct TrayInput<'a> {
    /// There is a signed-in workspace and no sign-in screen.
    pub signed_in: bool,
    /// The open workspace is connected, so pausing and the status can be sent.
    pub connected: bool,
    pub badge: DockBadge,
    /// Notifications are held now (a pause or the schedule): shown in the tooltip.
    pub held: bool,
    /// A pause is running (not only the schedule): the menu offers Resume.
    pub snoozed: bool,
    pub pause_options: &'a [PauseOption],
}

fn item(cmd: TrayCommand, label: &str, enabled: bool) -> TrayEntry {
    TrayEntry::Item {
        cmd,
        label: label.into(),
        enabled,
    }
}

/// The tray's glyph, tooltip and menu. Signed out: Open and Quit only.
pub fn tray_view(i: &TrayInput) -> TrayView {
    let (glyph, count) = match i.badge {
        DockBadge::None => (TrayGlyph::Plain, None),
        DockBadge::Dot => (TrayGlyph::Unread, None),
        DockBadge::Count(_) => (TrayGlyph::Mentions, i.badge.text()),
    };
    let mut tooltip = String::from("Rusty Slack");
    if i.signed_in {
        if i.badge != DockBadge::None {
            tooltip = format!("{tooltip}: {}", i.badge.describe());
        }
        if i.held {
            tooltip.push_str(" (notifications paused)");
        }
    }
    let mut entries = vec![item(TrayCommand::Open, "Open Rusty Slack", true)];
    if i.signed_in {
        entries.push(TrayEntry::Separator);
        entries.push(if i.snoozed {
            item(TrayCommand::Resume, "Resume notifications", i.connected)
        } else {
            TrayEntry::Submenu {
                label: "Pause notifications".into(),
                enabled: i.connected,
                items: i
                    .pause_options
                    .iter()
                    .map(|o| match o.kind {
                        Some(k) => (TrayCommand::Pause(k), o.label.clone()),
                        None => (TrayCommand::PauseCustom, format!("{}…", o.label)),
                    })
                    .collect(),
            }
        });
        entries.push(item(
            TrayCommand::SetStatus,
            "Update your status…",
            i.connected,
        ));
        entries.push(item(TrayCommand::Preferences, "Preferences…", true));
    }
    entries.push(TrayEntry::Separator);
    entries.push(item(TrayCommand::Quit, "Quit", true));
    TrayView {
        glyph,
        count,
        tooltip,
        entries,
    }
}

/// The Preferences toggle's label.
pub fn tray_setting_label(macos: bool) -> &'static str {
    if macos {
        "Show icon in the menu bar"
    } else {
        "Show tray icon"
    }
}

/// Whether the tray icon really is on screen: made, and no host reported it hidden (a desktop
/// without a tray, Explorer not running) or has yet to report it shown.
pub fn tray_live(created: bool, host_shown: Option<bool>) -> bool {
    created && host_shown == Some(true)
}

/// A closed window can be brought back: the Dock icon on macOS, a live tray icon elsewhere.
pub fn can_reopen(macos: bool, tray_live: bool) -> bool {
    macos || tray_live
}

/// The window is closed and nothing can bring it back any more: the app must open it itself.
pub fn must_reopen(macos: bool, tray_live: bool, window_closed: bool) -> bool {
    window_closed && !can_reopen(macos, tray_live)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Vec<PauseOption> {
        vec![
            PauseOption {
                label: "30 minutes".into(),
                kind: Some(PauseFor::Minutes(30)),
            },
            PauseOption {
                label: "Custom".into(),
                kind: None,
            },
        ]
    }

    fn input(opts: &[PauseOption]) -> TrayInput<'_> {
        TrayInput {
            signed_in: true,
            connected: true,
            badge: DockBadge::None,
            held: false,
            snoozed: false,
            pause_options: opts,
        }
    }

    fn labels(v: &TrayView) -> Vec<String> {
        v.entries
            .iter()
            .filter_map(|e| match e {
                TrayEntry::Item { label, .. } | TrayEntry::Submenu { label, .. } => {
                    Some(label.clone())
                }
                TrayEntry::Separator => None,
            })
            .collect()
    }

    #[test]
    fn signed_out_has_open_and_quit_only() {
        let o = options();
        let v = tray_view(&TrayInput {
            signed_in: false,
            // A leftover badge or pause cannot show without an account.
            badge: DockBadge::Count(3),
            held: true,
            ..input(&o)
        });
        assert_eq!(labels(&v), ["Open Rusty Slack", "Quit"], "no Preferences");
        assert_eq!(v.tooltip, "Rusty Slack");
    }

    #[test]
    fn signed_in_menu_in_order_with_the_existing_pause_durations() {
        let o = options();
        let v = tray_view(&input(&o));
        assert_eq!(
            labels(&v),
            [
                "Open Rusty Slack",
                "Pause notifications",
                "Update your status…",
                "Preferences…",
                "Quit"
            ]
        );
        let Some(TrayEntry::Submenu { items, .. }) = v
            .entries
            .iter()
            .find(|e| matches!(e, TrayEntry::Submenu { .. }))
        else {
            panic!("no submenu")
        };
        assert_eq!(
            items,
            &[
                (
                    TrayCommand::Pause(PauseFor::Minutes(30)),
                    "30 minutes".into()
                ),
                (TrayCommand::PauseCustom, "Custom…".into()),
            ]
        );
    }

    #[test]
    fn preferences_brings_the_window_back() {
        assert!(TrayCommand::Preferences.shows_window());
    }

    #[test]
    fn a_running_pause_offers_resume_instead() {
        let o = options();
        let v = tray_view(&TrayInput {
            snoozed: true,
            held: true,
            ..input(&o)
        });
        assert_eq!(
            labels(&v),
            [
                "Open Rusty Slack",
                "Resume notifications",
                "Update your status…",
                "Preferences…",
                "Quit"
            ]
        );
        assert!(v.tooltip.ends_with("(notifications paused)"));
    }

    #[test]
    fn offline_disables_what_needs_slack_but_not_open_or_quit() {
        let o = options();
        let v = tray_view(&TrayInput {
            connected: false,
            ..input(&o)
        });
        for e in &v.entries {
            match e {
                TrayEntry::Item { cmd, enabled, .. } => assert_eq!(
                    *enabled,
                    matches!(
                        cmd,
                        TrayCommand::Open | TrayCommand::Preferences | TrayCommand::Quit
                    ),
                    "{cmd:?}"
                ),
                TrayEntry::Submenu { enabled, .. } => assert!(!enabled),
                TrayEntry::Separator => {}
            }
        }
    }

    #[test]
    fn glyph_follows_the_dock_badge() {
        let o = options();
        let at = |badge| tray_view(&TrayInput { badge, ..input(&o) });
        assert_eq!(at(DockBadge::None).glyph, TrayGlyph::Plain);
        assert_eq!(at(DockBadge::Dot).glyph, TrayGlyph::Unread);
        let m = at(DockBadge::Count(120));
        assert_eq!(
            (m.glyph, m.count.as_deref()),
            (TrayGlyph::Mentions, Some("99+"))
        );
        assert_eq!(
            m.tooltip,
            "Rusty Slack: 99+ mentions, direct messages and reminders"
        );
        assert_eq!(at(DockBadge::Dot).count, None);
    }

    #[test]
    fn closing_keeps_running_only_while_the_tray_really_exists() {
        // A tray that was made but whose host hides it, or has not answered yet, does not count.
        assert!(!tray_live(true, None));
        assert!(tray_live(true, Some(true)));
        assert!(!tray_live(true, Some(false)));
        assert!(!tray_live(false, None));
        assert!(can_reopen(true, false));
        assert!(can_reopen(false, true));
        assert!(!can_reopen(false, false));
    }

    #[test]
    fn a_closed_window_comes_back_when_nothing_else_can_bring_it() {
        assert!(must_reopen(false, false, true));
        assert!(!must_reopen(false, true, true));
        assert!(!must_reopen(false, false, false));
        assert!(!must_reopen(true, false, true));
    }

    #[test]
    fn the_toggle_names_the_menu_bar_on_macos_only() {
        assert_eq!(tray_setting_label(true), "Show icon in the menu bar");
        assert_eq!(tray_setting_label(false), "Show tray icon");
    }
}
