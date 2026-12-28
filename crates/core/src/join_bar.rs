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
    /// `channel` is visited by its id alone and Slack's answer about it is still out. A failed
    /// answer ends this, and so does knowing that you are in it.
    pub(crate) fn unnamed(&self, channel: &str) -> bool {
        let visiting = self.open.window.visiting.as_ref();
        !self.convs.iter().any(|c| c.id == channel)
            && visiting.is_some_and(|v| {
                v.id == channel && v.kind == ConversationKind::Channel && v.name == channel
            })
            && !self.details.info_failed.contains(channel)
            && self.details.facts.get(channel).and_then(|f| f.member) != Some(true)
    }

    /// The bar of `channel`: only for a visited channel you are not in, and that is not
    /// archived. Until Slack says, a public channel the joined list lacks counts as one, so
    /// no message box shows first; a list not loaded yet lacks nothing.
    pub(crate) fn join_bar(&self, channel: &str) -> Option<JoinBar> {
        if self.convs.iter().any(|c| c.id == channel) {
            return None;
        }
        let visiting = self
            .open
            .window
            .visiting
            .as_ref()
            .filter(|v| v.id == channel && v.kind == ConversationKind::Channel)?;
        // A repeat jump knows your membership before the name: no bar that shows the id.
        if visiting.name == channel {
            return None;
        }
        let facts = self.details.facts.get(channel);
        if facts.is_some_and(|f| f.archived) {
            return None;
        }
        let private = visiting.is_private || facts.is_some_and(|f| f.private);
        match facts.and_then(|f| f.member) {
            Some(false) => {}
            None if !private && !self.convs.is_empty() => {}
            _ => return None,
        }
        Some(JoinBar {
            channel: channel.into(),
            name: visiting.name.clone(),
            private,
            joining: self.channels.joining.contains(channel),
            button_label: format!("Join #{}", visiting.name),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::model::Model;
    use slack_store::{ConversationKind, ConversationRecord};

    fn conv(id: &str, private: bool) -> ConversationRecord {
        ConversationRecord {
            id: id.into(),
            name: format!("name-{id}"),
            kind: ConversationKind::Channel,
            is_private: private,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: Vec::new(),
            last_read: None,
        }
    }

    #[test]
    fn unknown_membership_offers_to_join_only_a_public_channel_missing_from_a_loaded_list() {
        let mut m = Model::default();
        m.open.window.visiting = Some(conv("C9", false));
        // The joined list is not loaded: nothing says you are not in it.
        assert_eq!(m.join_bar("C9"), None);
        m.convs = vec![conv("C1", false)];
        assert!(m.join_bar("C9").is_some());
        m.open.window.visiting = Some(conv("C9", true));
        assert_eq!(m.join_bar("C9"), None);
        m.open.window.visiting = Some(conv("C1", false));
        assert_eq!(m.join_bar("C1"), None);
    }
}
