//! A click on a link in a message, and "Copy link" on one. Where a link goes is
//! `slack_core::route_link`'s call.

use super::{Pane, State};
use rune::Tx;
use slack_core::{Command, LinkRoute, LinkWorkspace};

impl State {
    /// Follows the link `url` of a message: a profile beside it, a conversation or message in
    /// the app, else the browser. From a dialog, always the browser: what the app would show
    /// is under it, and the form stays.
    pub(super) fn follow_link(&mut self, url: &str, tx: &mut Tx) {
        if self.view.dialog.is_some() {
            let _ = tx.open_url(url);
            return;
        }
        let workspaces: Vec<LinkWorkspace> = self
            .workspaces
            .iter()
            .map(|w| LinkWorkspace {
                team: &w.view.team_id,
                url: &w.view.workspace_url,
                status: &w.view.status,
            })
            .collect();
        let route = slack_core::route_link(url, &workspaces, self.active);
        // A profile link and a conversation may belong to the main window.
        let for_main = matches!(
            route,
            LinkRoute::Open { .. } | LinkRoute::Profile { team: Some(_), .. }
        );
        if !self.in_main() && for_main {
            if !self.follow_here(&route) {
                let url = url.to_string();
                self.hand_to_main(move |s, tx| s.follow_link(&url, tx));
            }
            return;
        }
        match route {
            LinkRoute::Profile { team: None, user } => {
                // No element to follow: the card hangs from where the mention was.
                let rect = tx.link_rect();
                self.open_profile(&user, "mention".into());
                self.profile_anchor_rect = rect;
            }
            // A profile link: the full profile, in the workspace the link names.
            LinkRoute::Profile { team, user } => {
                self.switch_to_team(team, tx);
                self.open_full_profile(&user, tx);
            }
            LinkRoute::Group(id) => self.open_group(id, tx),
            LinkRoute::Open {
                team,
                channel,
                ts,
                thread_ts,
            } => {
                self.switch_to_team(team, tx);
                self.command(Command::OpenLinked {
                    channel,
                    ts,
                    thread_ts,
                });
            }
            LinkRoute::Browser => {
                let _ = tx.open_url(url);
            }
        }
    }

    fn switch_to_team(&mut self, team: Option<String>, tx: &mut Tx) {
        let other = team.and_then(|t| self.workspaces.iter().position(|w| w.view.team_id == t));
        if let Some(i) = other {
            self.switch_to(i, tx);
        }
    }

    /// Copy link: the message's link (built by `slack_core`) on the clipboard, and a toast. A
    /// reply's link carries its thread.
    pub(super) fn copy_link(&mut self, pane: Pane, ts: &str, tx: &mut Tx) {
        let (Some(channel), Some(m)) = (self.pane_channel(pane), self.message_in(pane, ts)) else {
            return;
        };
        let link = slack_core::copied_link(
            &self.view.workspace_url,
            channel,
            ts,
            m.thread_ts.as_deref(),
            self.window_thread(),
        );
        self.copy_confirmed(link, "Link copied", tx);
    }
}
