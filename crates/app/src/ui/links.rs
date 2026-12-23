//! A click on a link in a message. Where it goes is `slack_core::route_link`'s call.

use super::State;
use rune::Tx;
use slack_core::{Command, LinkRoute};

impl State {
    /// Follows the link `url` of a message: a profile beside it, a conversation or message in
    /// the app, else the browser.
    pub(super) fn follow_link(&mut self, url: &str, tx: &mut Tx) {
        match slack_core::route_link(url, &[]) {
            LinkRoute::Profile(user) => {
                // No element to follow: the card hangs from where the mention was.
                let rect = tx.link_rect();
                self.open_profile(&user, "mention".into());
                self.profile_anchor_rect = rect;
            }
            LinkRoute::Open {
                channel,
                ts,
                thread_ts,
                ..
            } => self.command(Command::OpenLinked {
                channel,
                ts,
                thread_ts,
            }),
            LinkRoute::Browser => {
                let _ = tx.open_url(url);
            }
        }
    }
}
