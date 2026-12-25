//! The bar that stands in for the message box of a channel you are not in.

use crate::model::Model;
use slack_store::ConversationKind;

/// The bar in place of a composer: "You are viewing #name" and "Join channel".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinBar {
    pub channel: String,
    pub name: String,
    pub private: bool,
    /// The join runs: the button is disabled.
    pub joining: bool,
    /// The button's accessibility label.
    pub button_label: String,
}

/// The line of a bar in place of a composer, as one sentence.
pub(crate) fn viewing_sentence(name: &str, private: bool) -> String {
    match private {
        true => format!("You are viewing private channel {name}"),
        false => format!("You are viewing #{name}"),
    }
}

impl JoinBar {
    pub fn a11y_label(&self) -> String {
        viewing_sentence(&self.name, self.private)
    }
}

impl Model {
    /// The bar of `channel`: only for a visited channel Slack said you are not in, and that
    /// is not archived. While that is unknown the composer stays.
    pub(crate) fn join_bar(&self, channel: &str) -> Option<JoinBar> {
        if self.convs.iter().any(|c| c.id == channel) {
            return None;
        }
        let visiting = self
            .window
            .visiting
            .as_ref()
            .filter(|v| v.id == channel && v.kind == ConversationKind::Channel)?;
        // A repeat jump knows your membership before the name: no bar that shows the id.
        if visiting.name == channel {
            return None;
        }
        let facts = self.details.facts.get(channel)?;
        if facts.member != Some(false) || facts.archived {
            return None;
        }
        Some(JoinBar {
            channel: channel.into(),
            name: visiting.name.clone(),
            private: visiting.is_private || facts.private,
            joining: self.channels.joining.contains(channel),
            button_label: format!("Join #{}", visiting.name),
        })
    }
}
