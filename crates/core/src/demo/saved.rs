//! The demo's Later list (D7), from the demo store. Saved writes change memory only.

use crate::view::ts_num;
use chrono::{Duration, NaiveTime, TimeZone};
use chrono_tz::Tz;
use slack_api::{SavedFilter, SavedItem, SavedPage, SavedUpdate};
use slack_store::{ConversationKind, MessageRecord, Store};
use std::sync::Mutex;

/// In a live demo one reminder falls due this many seconds after the list is first asked for.
const DUE_SOON: i64 = 45;

pub(crate) struct DemoSaved {
    live: bool,
    /// The saved list once first asked for.
    items: Mutex<Option<Vec<SavedItem>>>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

fn item(channel: &str, ts: &str, created: i64, due: Option<i64>) -> SavedItem {
    SavedItem {
        channel: channel.into(),
        ts: ts.into(),
        item_type: "message".into(),
        date_created: Some(created),
        date_due: due,
        date_completed: None,
        is_archived: false,
        state: None,
    }
}

/// Top-level messages of every channel by others than `me`, newest first.
fn channel_messages(store: &Store, me: &str) -> slack_store::Result<Vec<MessageRecord>> {
    let mut top = Vec::new();
    for c in store.conversations()? {
        if c.kind == ConversationKind::Channel {
            top.extend(store.latest_messages(&c.id, super::FEED_SCAN)?);
        }
    }
    top.retain(|m| m.user.as_deref() != Some(me));
    top.sort_by_key(|m| std::cmp::Reverse(ts_num(&m.ts)));
    Ok(top)
}

/// Tomorrow at 9:00 in `tz`.
fn tomorrow_nine(tz: Tz) -> i64 {
    let day = chrono::Utc::now().with_timezone(&tz).date_naive() + Duration::days(1);
    let t = day.and_time(NaiveTime::from_hms_opt(9, 0, 0).unwrap());
    tz.from_local_datetime(&t)
        .earliest()
        .map_or_else(now, |d| d.timestamp())
}

impl DemoSaved {
    pub fn new(live: bool) -> Self {
        DemoSaved {
            live,
            items: Mutex::default(),
        }
    }

    /// Runs `f` on the list, made on first use: the newest three messages by others, one
    /// overdue by 2 hours, one due tomorrow at 9:00, one without a reminder; then one
    /// completed and one archived. A live demo adds one due in [`DUE_SOON`].
    fn with<T>(
        &self,
        store: &Store,
        me: &str,
        tz: Tz,
        f: impl FnOnce(&mut Vec<SavedItem>) -> T,
    ) -> slack_store::Result<T> {
        let mut items = self.items.lock().unwrap();
        if items.is_none() {
            let t = now();
            let dues = [Some(t - 2 * 3600), Some(tomorrow_nine(tz)), None];
            let soon = self.live.then_some(Some(t + DUE_SOON));
            let mut list: Vec<_> = channel_messages(store, me)?
                .iter()
                .zip(dues.into_iter().chain([None, None]).chain(soon))
                .enumerate()
                .map(|(n, (m, due))| item(&m.channel, &m.ts, t - 86_400 * (n as i64 + 1), due))
                .collect();
            if let Some(i) = list.get_mut(3) {
                i.date_completed = Some(t - 3600);
            }
            if let Some(i) = list.get_mut(4) {
                i.is_archived = true;
            }
            *items = Some(list);
        }
        Ok(f(items.as_mut().unwrap()))
    }

    pub fn list(
        &self,
        store: &Store,
        me: &str,
        tz: Tz,
        filter: SavedFilter,
    ) -> slack_store::Result<SavedPage> {
        let mut items = self.with(store, me, tz, |l| l.clone())?;
        items.retain(|i| match filter {
            SavedFilter::Saved => !i.is_archived && i.date_completed.is_none(),
            SavedFilter::Completed => !i.is_archived && i.date_completed.is_some(),
            SavedFilter::Archived => i.is_archived,
        });
        Ok(SavedPage {
            items,
            next_cursor: None,
        })
    }

    pub fn add(
        &self,
        store: &Store,
        me: &str,
        tz: Tz,
        channel: &str,
        ts: &str,
        due: Option<i64>,
    ) -> slack_store::Result<SavedItem> {
        self.with(store, me, tz, |l| {
            l.retain(|i| i.channel != channel || i.ts != ts);
            let new = item(channel, ts, now(), due);
            l.push(new.clone());
            new
        })
    }

    pub fn update(
        &self,
        store: &Store,
        me: &str,
        tz: Tz,
        channel: &str,
        ts: &str,
        update: Option<SavedUpdate>,
    ) -> slack_store::Result<()> {
        self.with(store, me, tz, |l| {
            let Some(update) = update else {
                l.retain(|i| i.channel != channel || i.ts != ts);
                return;
            };
            let Some(i) = l.iter_mut().find(|i| i.channel == channel && i.ts == ts) else {
                return;
            };
            match update {
                SavedUpdate::Complete => i.date_completed = Some(now()),
                SavedUpdate::Uncomplete => i.date_completed = None,
                SavedUpdate::Due(due) => i.date_due = due,
            }
        })
    }
}
