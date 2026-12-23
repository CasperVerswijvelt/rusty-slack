//! Which threads you follow, as far as the app knows, in memory only: what Slack said
//! (`subscribed`, `thread_subscribed`) and what your own replies and mentions prove. Nothing
//! said about a thread is unknown, unless its parent is yours.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

#[derive(Clone, Copy)]
enum Follow {
    Followed,
    /// A fetch said `subscribed: false`, which also covers a thread you never followed.
    Not,
    /// You unfollowed it, as a live event said.
    Left,
}

#[derive(Default)]
pub(crate) struct Follows(HashMap<(String, String), Follow>);

impl Follows {
    /// A live event said you follow thread `root` of `channel`, or left it. Also your own
    /// reply: it follows the thread, also one you left.
    pub fn set(&mut self, channel: &str, root: &str, followed: bool) {
        let state = if followed {
            Follow::Followed
        } else {
            Follow::Left
        };
        self.0
            .insert((channel.to_string(), root.to_string()), state);
    }

    /// A fetch said you follow the thread, or do not. It does not tell that you left, so an
    /// unfollow from before a restart is unknown in direct and group messages.
    pub fn fetched(&mut self, channel: &str, root: &str, followed: bool) {
        match self.0.entry((channel.to_string(), root.to_string())) {
            Entry::Occupied(e) if !followed && matches!(e.get(), Follow::Left) => {}
            e => {
                e.insert_entry(fetched_state(followed));
            }
        }
    }

    /// You were mentioned in the thread: followed, unless Slack said otherwise.
    pub fn mentioned(&mut self, channel: &str, root: &str) {
        self.0
            .entry((channel.to_string(), root.to_string()))
            .or_insert(Follow::Followed);
    }

    /// Takes what fetched or changed messages of `channel` say about their threads.
    pub fn seen(&mut self, channel: &str, msgs: &[slack_api::Message]) {
        for m in msgs {
            if let Some(followed) = m.subscribed {
                self.fetched(channel, &m.ts, followed);
            }
        }
    }

    /// Slack's threads list says you follow the thread. Anything known already is as new or
    /// newer and stays.
    pub fn listed(&mut self, channel: &str, root: &str, followed: bool) {
        self.0
            .entry((channel.to_string(), root.to_string()))
            .or_insert(fetched_state(followed));
    }

    /// Whether you follow the thread; `Some(false)`: you left it, `None`: not known, or only
    /// fetched as not followed. `parent_is_yours`: the thread's parent is yours or mentions
    /// you, which counts only while nothing else is known.
    pub fn follows(&self, channel: &str, root: &str, parent_is_yours: bool) -> Option<bool> {
        match self.0.get(&(channel.to_string(), root.to_string())) {
            Some(Follow::Followed) => Some(true),
            Some(Follow::Left) => Some(false),
            Some(Follow::Not) => None,
            None => parent_is_yours.then_some(true),
        }
    }
}

fn fetched_state(followed: bool) -> Follow {
    if followed {
        Follow::Followed
    } else {
        Follow::Not
    }
}
