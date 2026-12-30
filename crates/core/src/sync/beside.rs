//! Whether a publish changes what a conversation window draws.

use super::ViewState;

impl ViewState {
    /// Whether a conversation window that drew `self` draws the same from `next`. Both are that
    /// window's ([`ViewState::for_window`]). Of the sidebar and of who is typing only its own
    /// conversation counts, and what only the main window draws is left out. What the composer
    /// lists draw from counts while the window has one (`lists`). Any other field counts, so a
    /// new one does until it is named here. Both are left as they were.
    pub fn draws_beside_as(&mut self, next: &mut ViewState, lists: bool) -> bool {
        if self.open_row(&self.open) != next.open_row(&next.open) {
            return false;
        }
        let channel = next.open.selected.clone();
        let here = |v: &ViewState| {
            let all = v.typing.iter();
            let own = all.filter(|t| Some(&t.channel) == channel.as_ref());
            own.cloned().collect::<Vec<_>>()
        };
        if here(self) != here(next) {
            return false;
        }
        // Taken out to compare, not copied.
        let (mine, theirs) = (self.take_unseen(lists), next.take_unseen(lists));
        let same = self == next;
        self.put_unseen(mine);
        next.put_unseen(theirs);
        same
    }

    fn take_unseen(&mut self, lists: bool) -> Unseen {
        use std::mem::take;
        Unseen(
            (!lists).then(|| take(&mut self.open.autocomplete)),
            take(&mut self.sections),
            take(&mut self.typing),
            take(&mut self.any_unread),
            take(&mut self.activity_unread),
            take(&mut self.later_due),
            take(&mut self.top_items),
            take(&mut self.hidden_top_items),
            take(&mut self.reopen_window),
        )
    }

    fn put_unseen(&mut self, unseen: Unseen) {
        let Unseen(autocomplete, sections, typing, any, activity, later, top, hidden, reopen) =
            unseen;
        if let Some(autocomplete) = autocomplete {
            self.open.autocomplete = autocomplete;
        }
        self.sections = sections;
        self.typing = typing;
        self.any_unread = any;
        self.activity_unread = activity;
        self.later_due = later;
        self.top_items = top;
        self.hidden_top_items = hidden;
        self.reopen_window = reopen;
    }
}

/// The fields a comparison leaves out.
struct Unseen(
    Option<std::sync::Arc<crate::autocomplete::AcData>>,
    Vec<crate::view::SidebarSection>,
    Vec<crate::typing::TypingEntry>,
    bool,
    u32,
    u32,
    Vec<crate::views::TopItem>,
    Vec<crate::views::TopItem>,
    Option<String>,
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::header::tests::{row, view as window};
    use crate::typing::TypingEntry;
    use crate::view::ChannelKind::Channel;

    fn view() -> ViewState {
        window(
            vec![row("C1", "dev", Channel), row("C2", "ops", Channel)],
            "C1",
        )
    }

    fn typing(channel: &str) -> TypingEntry {
        TypingEntry {
            channel: channel.into(),
            thread_ts: None,
            user: "U1".into(),
            name: "Ana".into(),
        }
    }

    #[test]
    fn a_window_draws_its_own_conversation_and_not_the_rest_of_the_sidebar() {
        let same = |change: fn(&mut ViewState)| {
            let (mut old, mut next) = (view(), view());
            change(&mut next);
            let kept = next.clone();
            let same = old.draws_beside_as(&mut next, false);
            assert_eq!((old, next), (view(), kept));
            same
        };
        assert!(same(|v| v.sections[0].rows[1].unread = true));
        assert!(same(|v| v.any_unread = true));
        assert!(same(|v| v.typing.push(typing("C2"))));
        assert!(!same(|v| v.sections[0].rows[0].starred = true));
        assert!(!same(|v| v.typing.push(typing("C1"))));
        assert!(!same(|v| v.open.channel_topic = "new".into()));
        assert!(!same(|v| v.self_name = "Bo".into()));

        // The composer lists' data counts only for an open list.
        let data = |v: &mut ViewState| {
            std::sync::Arc::make_mut(&mut v.open.autocomplete).in_general = true;
        };
        assert!(same(data));
        let (mut old, mut next) = (view(), view());
        data(&mut next);
        assert!(!old.draws_beside_as(&mut next, true));
    }
}
