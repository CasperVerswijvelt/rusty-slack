//! The demo's pins and bookmarks (D13, D14): the first pinned channel of the profile (#general)
//! starts with 2 pins, one by you, and 4 bookmarks, one a folder of 2 links; every other [`Profile::pins`] channel keeps
//! the one pin `has:pin` finds. Changes live in memory.

use super::channels::slack;
use super::search::nth_back;
use super::{Data, DemoSource};
use crate::view::ts_num;
use slack_api::{Bookmark, BookmarkChange, PinnedItem};
use std::collections::HashMap;
use std::sync::Mutex;

/// How many messages further back the second #general pin is.
const EXTRA_PIN_BACK: usize = 5;

/// (channel, ts, who pinned it, unix seconds).
type Pin = (String, String, String, i64);

pub(crate) struct DemoPins {
    pins: Mutex<Vec<Pin>>,
    bookmarks: Mutex<HashMap<String, Vec<Bookmark>>>,
    next: Mutex<usize>,
}

fn bookmark(id: &str, title: &str, rank: &str, link: Option<&str>, kind: &str) -> Bookmark {
    Bookmark {
        id: id.into(),
        title: title.into(),
        link: link.map(Into::into),
        emoji: None,
        icon_url: None,
        kind: kind.into(),
        rank: rank.into(),
        parent_id: None,
    }
}

impl DemoPins {
    pub fn new(data: &Data) -> Self {
        let p = data.profile;
        let (other, me) = (p.users[1].0, p.self_id());
        let created = |ts: &str| ts_num(ts).0 + 600;
        let mut pins: Vec<Pin> = Vec::new();
        for &(channel, back) in p.pins {
            if let Some(ts) = nth_back(data, channel, back) {
                pins.push((channel.into(), ts.clone(), other.into(), created(&ts)));
            }
        }
        let mut bookmarks = HashMap::new();
        if let Some(&(general, back)) = p.pins.first() {
            if let Some(ts) = nth_back(data, general, back + EXTRA_PIN_BACK) {
                pins.push((general.into(), ts.clone(), me.into(), created(&ts)));
            }
            let mut handbook = bookmark(
                "BkDemo1",
                "Team handbook",
                "0001",
                Some("https://example.com/handbook"),
                "link",
            );
            handbook.emoji = Some(":books:".into());
            let mut roadmap = bookmark(
                "BkDemo2",
                "Roadmap",
                "0002",
                Some("https://example.com/roadmap"),
                "link",
            );
            roadmap.icon_url = Some("demo:avatar-4".into());
            let plan = bookmark("BkDemo3", "Q3 plan.pdf", "0003", None, "file");
            // Ranked between the last one and the first added.
            let folder = bookmark("BkDemoDir", "Runbooks", "0003a", None, "local_folder");
            let inside = |id, title, rank, link| Bookmark {
                parent_id: Some(folder.id.clone()),
                ..bookmark(id, title, rank, Some(link), "link")
            };
            let deploy = inside(
                "BkDemoDir1",
                "Deploy steps",
                "0003b",
                "https://example.com/deploy",
            );
            let on_call = inside(
                "BkDemoDir2",
                "On call guide",
                "0003c",
                "https://example.com/on-call",
            );
            let list = vec![handbook, roadmap, plan, folder, deploy, on_call];
            bookmarks.insert(general.to_string(), list);
        }
        DemoPins {
            pins: Mutex::new(pins),
            bookmarks: Mutex::new(bookmarks),
            next: Mutex::new(4),
        }
    }

    /// Whether the message is pinned: what flags it in a store ([`super::fill`]).
    pub fn has(&self, channel: &str, ts: &str) -> bool {
        let pins = self.pins.lock().unwrap();
        pins.iter().any(|p| p.0 == channel && p.1 == ts)
    }

    pub fn add(&self, channel: &str, ts: &str, by: &str) {
        let mut pins = self.pins.lock().unwrap();
        pins.retain(|p| p.0 != channel || p.1 != ts);
        let now = chrono::Utc::now().timestamp();
        pins.push((channel.into(), ts.into(), by.into(), now));
    }

    pub fn remove(&self, channel: &str, ts: &str) {
        self.pins
            .lock()
            .unwrap()
            .retain(|p| p.0 != channel || p.1 != ts);
    }

    /// The channel's pinned messages, newest pinned first.
    pub fn list(&self, src: &DemoSource, channel: &str) -> slack_api::Result<Vec<PinnedItem>> {
        let mut mine: Vec<Pin> = self
            .pins
            .lock()
            .unwrap()
            .iter()
            .filter(|p| p.0 == channel)
            .cloned()
            .collect();
        mine.sort_by_key(|p| std::cmp::Reverse(p.3));
        let mut out = Vec::new();
        for (_, ts, by, created) in mine {
            let found = src.read(|s| s.thread_messages(channel, &ts))?;
            if let Some(m) = found.into_iter().find(|m| m.ts == ts) {
                out.push(PinnedItem {
                    created: Some(created),
                    created_by: Some(by),
                    message: super::api_message(m),
                });
            }
        }
        Ok(out)
    }

    pub fn bookmarks(&self, channel: &str) -> Vec<Bookmark> {
        let all = self.bookmarks.lock().unwrap();
        let mut list = all.get(channel).cloned().unwrap_or_default();
        list.sort_by(|a, b| a.rank.cmp(&b.rank));
        list
    }

    /// Adds a link, in folder `parent` when given, or a folder when there is no `link`.
    pub fn add_bookmark(
        &self,
        channel: &str,
        title: &str,
        link: Option<&str>,
        emoji: Option<&str>,
        parent: Option<&str>,
    ) -> Bookmark {
        let n = {
            let mut next = self.next.lock().unwrap();
            *next += 1;
            *next - 1
        };
        let mut b = bookmark(
            &format!("BkDemo{n}"),
            title,
            &format!("{n:04}"),
            link,
            if link.is_some() {
                "link"
            } else {
                "local_folder"
            },
        );
        b.emoji = emoji.map(Into::into);
        b.parent_id = parent.map(Into::into);
        self.bookmarks
            .lock()
            .unwrap()
            .entry(channel.into())
            .or_default()
            .push(b.clone());
        b
    }

    pub fn edit_bookmark(
        &self,
        channel: &str,
        id: &str,
        change: &BookmarkChange,
    ) -> slack_api::Result<Bookmark> {
        let mut all = self.bookmarks.lock().unwrap();
        let b = all
            .get_mut(channel)
            .and_then(|l| l.iter_mut().find(|b| b.id == id))
            .ok_or_else(|| slack("not_found"))?;
        b.title = change.title.clone();
        if let Some(link) = &change.link {
            b.link = Some(link.clone());
        }
        if let Some(emoji) = &change.emoji {
            b.emoji = Some(emoji.clone()).filter(|e| !e.is_empty());
        }
        Ok(b.clone())
    }

    /// A folder goes with its links; one that holds anything else is refused.
    pub fn remove_bookmark(&self, channel: &str, id: &str) -> slack_api::Result<()> {
        let mut all = self.bookmarks.lock().unwrap();
        let Some(list) = all.get_mut(channel) else {
            return Ok(());
        };
        let inside = |b: &Bookmark| b.parent_id.as_deref() == Some(id);
        if list.iter().any(|b| inside(b) && b.kind != "link") {
            return Err(slack("folder_not_empty"));
        }
        list.retain(|b| b.id != id && !inside(b));
        Ok(())
    }

    /// `ids` trade places among themselves; the others stay where they are.
    pub fn reorder_bookmarks(&self, channel: &str, ids: &[String]) -> slack_api::Result<()> {
        let mut all = self.bookmarks.lock().unwrap();
        let list = all.get_mut(channel).ok_or_else(|| slack("not_found"))?;
        let mut ranks = Vec::new();
        for id in ids {
            let b = list.iter().find(|b| b.id == *id);
            ranks.push(b.ok_or_else(|| slack("not_found"))?.rank.clone());
        }
        ranks.sort();
        for b in list {
            if let Some(at) = ids.iter().position(|id| *id == b.id) {
                b.rank = ranks[at].clone();
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DemoWorkspace, build_for, fill};
    use super::*;
    use slack_store::Store;

    /// A first open draws the cache: its "Pinned" lines must be there already.
    #[test]
    fn the_warm_cache_carries_the_pins() {
        for workspace in [DemoWorkspace::Main, DemoWorkspace::Second] {
            let data = build_for(workspace);
            let cache = Store::open_in_memory().unwrap();
            fill(&cache, &data).unwrap();
            let src = DemoSource::new(&data, false, chrono_tz::UTC);
            for &(channel, _) in data.profile.pins {
                let pinned = src.pin_state.list(&src, channel).unwrap();
                assert!(!pinned.is_empty());
                for item in pinned {
                    let m = cache.message(channel, &item.message.ts).unwrap();
                    assert_eq!(m.expect("cached").pinned_to, [channel]);
                }
            }
        }
    }
}
