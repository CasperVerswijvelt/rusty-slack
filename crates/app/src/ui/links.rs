//! A click on a link in a message. Where it goes is `slack_core::route_link`'s call.

use super::State;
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
        if !self.in_main() && matches!(route, LinkRoute::Open { .. }) {
            if !self.follow_here(&route) {
                let url = url.to_string();
                self.hand_to_main(move |s, tx| s.follow_link(&url, tx));
            }
            return;
        }
        match route {
            LinkRoute::Profile(user) => {
                // No element to follow: the card hangs from where the mention was.
                let rect = tx.link_rect();
                self.open_profile(&user, "mention".into());
                self.profile_anchor_rect = rect;
            }
            LinkRoute::Group(id) => self.open_group(id, tx),
            LinkRoute::Open {
                team,
                channel,
                ts,
                thread_ts,
            } => {
                let other =
                    team.and_then(|t| self.workspaces.iter().position(|w| w.view.team_id == t));
                if let Some(i) = other {
                    self.switch_to(i, tx);
                }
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
}
