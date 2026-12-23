//! Which threads you follow, as far as the app knows, in memory only: what Slack said
//! (`subscribed`, `thread_subscribed`) and what your own replies and mentions prove. Nothing
//! said about a thread is unknown, unless its parent is yours.

use std::collections::HashMap;

#[derive(Default)]
pub(crate) struct Follows(HashMap<(String, String), bool>);

impl Follows {
    /// Slack said you follow thread `root` of `channel`, or do not. Also your own reply: it
    /// follows the thread, also one you left.
    pub fn set(&mut self, channel: &str, root: &str, followed: bool) {
        self.0
            .insert((channel.to_string(), root.to_string()), followed);
    }

    /// You were mentioned in the thread: followed, unless Slack said otherwise.
    pub fn mentioned(&mut self, channel: &str, root: &str) {
        self.0
            .entry((channel.to_string(), root.to_string()))
            .or_insert(true);
    }

    /// Takes what fetched or changed messages of `channel` say about their threads.
    pub fn seen(&mut self, channel: &str, msgs: &[slack_api::Message]) {
        for m in msgs {
            if let Some(followed) = m.subscribed {
                self.set(channel, &m.ts, followed);
            }
        }
    }

    /// Slack's threads list says you follow the thread. Anything known already is as new or
    /// newer and stays.
    pub fn listed(&mut self, channel: &str, root: &str, followed: bool) {
        self.0
            .entry((channel.to_string(), root.to_string()))
            .or_insert(followed);
    }

    /// Whether you follow the thread; `Some(false)`: you do not (you left it), `None`: not
    /// known. `parent_is_yours`: the thread's parent is yours or mentions you, which counts
    /// only while nothing else is known.
    pub fn follows(&self, channel: &str, root: &str, parent_is_yours: bool) -> Option<bool> {
        self.0
            .get(&(channel.to_string(), root.to_string()))
            .copied()
            .or(parent_is_yours.then_some(true))
    }
}
