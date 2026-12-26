//! What stands in for the message box of a channel you cannot write in.

use crate::details::rights;
use crate::join_bar::JoinBar;
use crate::model::Model;
use crate::sync::ViewState;
use slack_store::ConversationKind;

/// The bar in place of a composer. Whoever asks whether there is a box to write in asks for
/// this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComposerBar {
    /// You are not in the channel.
    Join(JoinBar),
    Archived(ArchivedBar),
    /// Slack has not named the visited channel yet: neither a box nor a claim about it.
    Pending,
}

/// "You are viewing #name, an archived channel", with "Unarchive" and "Close channel".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchivedBar {
    pub channel: String,
    pub name: String,
    pub private: bool,
    /// "Unarchive" is offered.
    pub can_unarchive: bool,
    /// The unarchive runs: the button is disabled.
    pub unarchiving: bool,
}

impl ArchivedBar {
    pub fn a11y_label(&self) -> String {
        let line = crate::join_bar::viewing_sentence(&self.name, self.private);
        format!("{line}, an archived channel")
    }
}

impl ComposerBar {
    pub fn join(&self) -> Option<&JoinBar> {
        match self {
            ComposerBar::Join(bar) => Some(bar),
            ComposerBar::Archived(_) | ComposerBar::Pending => None,
        }
    }

    pub fn archived(&self) -> Option<&ArchivedBar> {
        match self {
            ComposerBar::Archived(bar) => Some(bar),
            ComposerBar::Join(_) | ComposerBar::Pending => None,
        }
    }
}

impl ViewState {
    /// Whether `channel`, open in a pane, is archived: Slack then refuses reactions, pins, edits,
    /// deletes and every change of its bookmarks, and the controls for them are disabled.
    pub fn is_archived(&self, channel: &str) -> bool {
        let thread = self.thread.as_ref().and_then(|t| t.composer_bar.as_ref());
        let bars = [self.composer_bar.as_ref(), thread].into_iter().flatten();
        bars.filter_map(ComposerBar::archived)
            .any(|bar| bar.channel == channel)
    }
}

impl Model {
    /// The bar in place of the composers of `channel`.
    pub(crate) fn composer_bar(&self, channel: &str) -> Option<ComposerBar> {
        let archived = self.archived_bar(channel).map(ComposerBar::Archived);
        archived
            .or_else(|| self.join_bar(channel).map(ComposerBar::Join))
            .or_else(|| self.unnamed(channel).then_some(ComposerBar::Pending))
    }

    /// Whether nothing can be sent to `channel`: it is archived. Every send asks this.
    pub(crate) fn refuses_sends(&self, channel: &str) -> bool {
        // A channel never opened has no facts, only the change.
        let settled = self.details.settled.get(channel);
        self.details.facts.get(channel).is_some_and(|f| f.archived)
            || settled.is_some_and(|s| matches!(s.archived, Some((_, true))))
    }

    /// Whether `channel` is known to take a send. An open box may still turn out archived or left,
    /// until Slack's answer of this run.
    pub(crate) fn takes_sends(&self, channel: &str) -> bool {
        let Some(conv) = self.details_conv(channel) else {
            return false;
        };
        let facts = self.details.facts.get(channel);
        let known = conv.kind != ConversationKind::Channel
            || match self.convs.iter().any(|c| c.id == channel) {
                true => facts.is_some(),
                false => facts.is_some_and(|f| f.member == Some(true)),
            };
        known && self.composer_bar(channel).is_none() && !self.refuses_sends(channel)
    }

    fn archived_bar(&self, channel: &str) -> Option<ArchivedBar> {
        if !self.refuses_sends(channel) {
            return None;
        }
        let facts = self.details.facts.get(channel)?;
        let conv = self.details_conv(channel)?;
        // A repeat jump knows it is archived before the name: no bar that shows the id.
        if conv.kind != ConversationKind::Channel || conv.name == channel {
            return None;
        }
        let me = self.self_id.as_deref().unwrap_or_default();
        Some(ArchivedBar {
            channel: channel.into(),
            name: conv.name.clone(),
            private: conv.is_private || facts.private,
            can_unarchive: rights(facts, me, self.self_admin, self.switches).unarchive,
            unarchiving: self.channels.unarchiving.contains(channel),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::ArchivedBar;
    use crate::model::Model;

    #[test]
    fn a_channel_never_opened_and_archived_refuses_sends() {
        let mut m = Model::default();
        m.archived("C1");
        assert!(m.refuses_sends("C1"));
        m.settle_archived("C1", false);
        assert!(!m.refuses_sends("C1"));
    }

    #[test]
    fn a_bar_says_where_you_are_and_what_the_lock_and_the_suffix_show() {
        let bar = ArchivedBar {
            channel: "C1".into(),
            name: "old".into(),
            private: true,
            can_unarchive: false,
            unarchiving: false,
        };
        assert_eq!(
            bar.a11y_label(),
            "You are viewing private channel old, an archived channel"
        );
    }
}
