//! The demo's Activity feed (D8): 6 items from the demo store, 2 of each kind, 3 unread
//! until marked. Marks change memory only.

use crate::view::ts_num;
use slack_api::{ActivityEntry, ActivityItem, ActivityKind, ActivityPage, Message};
use slack_store::{ConversationKind, MessageRecord, Store};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

/// Items of an older test page: enough to fill a list's column.
const PER_PAGE: usize = 8;

/// Items of each kind.
const PER_KIND: usize = 2;

#[derive(Default)]
pub(crate) struct DemoActivity {
    /// Keys whose read state was changed: true is unread.
    marked: Mutex<HashMap<String, bool>>,
}

/// Who the demo's items are about: you and two others who react.
pub(crate) struct People<'a> {
    pub me: &'a str,
    pub reactors: [&'a str; 2],
}

fn item(item_type: &str, m: &MessageRecord, ts: &str, unread: bool) -> ActivityItem {
    ActivityItem {
        key: format!("{item_type}-{}-{ts}", m.channel),
        feed_ts: ts.to_string(),
        is_unread: unread,
        item_type: item_type.to_string(),
        kind: ActivityKind::parse(item_type),
        channel: Some(m.channel.clone()),
        ts: Some(ts.to_string()),
        thread_ts: m.thread_ts.clone(),
        author: m.user.clone(),
        reaction: None,
        reactor: None,
        unread_replies: 0,
    }
}

impl DemoActivity {
    /// One page with the items of `types`: everything on the first, then the older test pages.
    pub fn feed(
        &self,
        store: &Store,
        people: &People,
        types: &[&str],
        cursor: Option<&str>,
    ) -> slack_store::Result<ActivityPage> {
        let pages = super::older_activity();
        let next = |page: usize| (page < pages).then(|| (page + 1).to_string());
        if let Some(page) = cursor {
            let page: usize = page.parse().unwrap_or(0);
            let first = all(store, people)?.into_iter().next();
            let older = |n: usize| {
                let mut i = first.clone()?;
                i.key = format!("older-{page}-{n}");
                i.feed_ts = format!("{}.{n:06}", 1000 - page);
                i.is_unread = page == pages && n + 1 == PER_PAGE;
                Some(i)
            };
            return Ok(ActivityPage {
                items: (0..PER_PAGE).filter_map(older).collect(),
                next_cursor: next(page),
            });
        }
        let marked = self.marked.lock().unwrap();
        let items = all(store, people)?
            .into_iter()
            .filter(|i| types.contains(&i.item_type.as_str()))
            .map(|mut i| {
                if let Some(unread) = marked.get(&i.key) {
                    i.is_unread = *unread;
                }
                i
            })
            .collect();
        Ok(ActivityPage {
            items,
            next_cursor: next(0),
        })
    }

    /// `activity.markRead` and `markUnread`: always succeed.
    pub fn mark(&self, entries: &[ActivityEntry], read: bool) {
        let mut marked = self.marked.lock().unwrap();
        for e in entries {
            marked.insert(e.key.clone(), !read);
        }
    }
}

/// `messages.list` over the demo store.
pub(crate) fn messages(
    store: &Store,
    ids: &[(String, Vec<String>)],
    api: impl Fn(MessageRecord) -> Message,
) -> slack_store::Result<HashMap<String, Vec<Message>>> {
    let mut out: HashMap<String, Vec<Message>> = HashMap::new();
    for (channel, list) in ids {
        for ts in list {
            if let Some(m) = store.message(channel, ts)? {
                out.entry(channel.clone()).or_default().push(api(m));
            }
        }
    }
    Ok(out)
}

/// The demo's items, newest first: mentions of you (else anyone else's messages), the
/// threads with the newest replies, and reactions to your messages. The newest of each kind
/// starts unread.
fn all(store: &Store, people: &People) -> slack_store::Result<Vec<ActivityItem>> {
    let mut top: Vec<MessageRecord> = Vec::new();
    for c in store.conversations()? {
        if c.kind == ConversationKind::Channel {
            top.extend(store.latest_messages(&c.id, super::FEED_SCAN)?);
        }
    }
    top.sort_by_key(|m| std::cmp::Reverse(ts_num(&m.ts)));
    let me = people.me;
    let mention = format!("<@{me}>");
    let others = top.iter().filter(|m| m.user.as_deref() != Some(me));
    let mut mentions: Vec<&MessageRecord> = others
        .clone()
        .filter(|m| m.text.contains(&mention))
        .take(PER_KIND)
        .collect();
    let mut rest = others.filter(|m| !m.text.contains(&mention));
    while mentions.len() < PER_KIND {
        let Some(m) = rest.next() else { break };
        mentions.push(m);
    }
    let mut items = Vec::new();
    for (n, m) in mentions.into_iter().enumerate() {
        let item_type = if m.text.contains(&mention) {
            "at_user"
        } else {
            "keyword"
        };
        items.push(item(item_type, m, &m.ts, n == 0));
    }
    let mut roots: Vec<&MessageRecord> = top
        .iter()
        .filter(|m| m.reply_count > 0 && m.latest_reply.is_some())
        .collect();
    roots.sort_by_key(|m| std::cmp::Reverse(m.latest_reply.as_deref().map(ts_num)));
    for (n, root) in roots.into_iter().take(PER_KIND).enumerate() {
        let latest = root.latest_reply.clone().unwrap_or_default();
        let reply = store.message(&root.channel, &latest)?;
        let mut i = item("thread_v2", root, &latest, n == 0);
        i.key = format!("thread_v2-{}-{}", root.channel, root.ts);
        i.thread_ts = Some(root.ts.clone());
        i.author = reply.and_then(|r| r.user);
        i.unread_replies = if n == 0 { 2 } else { 0 };
        items.push(i);
    }
    let mine: HashSet<&str> = top
        .iter()
        .filter(|m| m.user.as_deref() == Some(me))
        .map(|m| m.ts.as_str())
        .collect();
    let reacted = top
        .iter()
        .filter(|m| mine.contains(m.ts.as_str()))
        .chain(top.iter().filter(|m| !mine.contains(m.ts.as_str())));
    for (n, m) in reacted.take(PER_KIND).enumerate() {
        let mut i = item("message_reaction", m, &m.ts, n == 0);
        i.reaction = Some(
            m.reactions
                .first()
                .map_or_else(|| "tada".to_string(), |r| r.name.clone()),
        );
        i.reactor = Some(people.reactors[n % 2].to_string());
        items.push(i);
    }
    items.sort_by_key(|i| std::cmp::Reverse(ts_num(&i.feed_ts)));
    Ok(items)
}
