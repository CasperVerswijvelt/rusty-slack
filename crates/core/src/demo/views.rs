//! The demo's followed threads (`subscriptions.thread.*`): the 3 threads with the newest
//! replies, the 2 newest unread until marked read. Marks change memory only.

use crate::demo::api_message;
use crate::view::ts_num;
use slack_api::{ThreadSummary, ThreadsView};
use slack_store::{ConversationKind, MessageRecord, Store};
use std::collections::HashSet;
use std::sync::Mutex;

/// Followed threads the demo shows.
const FOLLOWED: usize = 3;
/// Of those, the newest this many start unread.
const UNREAD: usize = 2;
/// Unread replies of an unread thread, its newest.
const UNREAD_REPLIES: usize = 2;

#[derive(Default)]
pub(crate) struct DemoViews {
    /// Roots of threads marked read.
    read: Mutex<HashSet<String>>,
}

impl DemoViews {
    /// One page of followed threads: everything on the first, nothing after.
    pub fn threads(
        &self,
        store: &Store,
        current_ts: Option<&str>,
    ) -> slack_store::Result<ThreadsView> {
        if current_ts.is_some() {
            return Ok(ThreadsView::default());
        }
        let mut roots: Vec<MessageRecord> = Vec::new();
        for c in store.conversations()? {
            if c.kind != ConversationKind::Channel {
                continue;
            }
            let msgs = store.latest_messages(&c.id, super::FEED_SCAN)?;
            roots.extend(
                msgs.into_iter()
                    .filter(|m| m.reply_count > 0 && m.latest_reply.is_some()),
            );
        }
        roots.sort_by_key(|m| std::cmp::Reverse(m.latest_reply.as_deref().map(ts_num)));
        let read = self.read.lock().unwrap();
        let mut threads = Vec::new();
        for (i, root) in roots.into_iter().take(FOLLOWED).enumerate() {
            let replies: Vec<MessageRecord> = store
                .thread_messages(&root.channel, &root.ts)?
                .into_iter()
                .filter(|m| m.ts != root.ts)
                .collect();
            let unread = i < UNREAD && !read.contains(&root.ts);
            let latest = root.latest_reply.clone();
            let unread_replies = if unread {
                let from = replies.len().saturating_sub(UNREAD_REPLIES);
                replies[from..].iter().cloned().map(api_message).collect()
            } else {
                Vec::new()
            };
            threads.push(ThreadSummary {
                channel: root.channel.clone(),
                last_read: if unread {
                    Some(root.ts.clone())
                } else {
                    latest
                },
                root: api_message(root),
                subscribed: true,
                latest_replies: replies.into_iter().map(api_message).collect(),
                unread_replies: Some(unread_replies),
            });
        }
        let total = threads
            .iter()
            .map(|t| t.unread_replies.as_ref().map_or(0, |r| r.len() as u32))
            .sum();
        Ok(ThreadsView {
            max_ts: threads.first().and_then(|t| t.root.latest_reply.clone()),
            threads,
            has_more: false,
            total_unread_replies: total,
            new_threads_count: 0,
        })
    }

    /// `subscriptions.thread.mark`: always succeeds.
    pub fn mark(&self, thread_ts: &str, read: bool) {
        let mut set = self.read.lock().unwrap();
        if read {
            set.insert(thread_ts.to_string());
        } else {
            set.remove(thread_ts);
        }
    }
}
