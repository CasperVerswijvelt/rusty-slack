//! The demo's sidebar sections. Writes change them in memory and always succeed.

use slack_api::{ChannelSection, SectionKind, SectionsPage};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

/// (id, name, type, channel ids) in sidebar order.
type DemoSection = (
    &'static str,
    &'static str,
    SectionKind,
    &'static [&'static str],
);

/// Main: Starred (two channels and a DM), a custom Projects section, then the built-ins.
fn main() -> Vec<DemoSection> {
    vec![
        (
            "LDEMOSTAR",
            "",
            SectionKind::Stars,
            &["CDEMOGEN", "CDEMOFIRE", "DDEMO1"],
        ),
        (
            "LDEMOPROJ",
            "Projects",
            SectionKind::Standard,
            &["CDEMOENG", "CDEMODSN", "CDEMORND"],
        ),
        ("LDEMOCHAN", "", SectionKind::Channels, &[]),
        ("LDEMODMS", "", SectionKind::DirectMessages, &[]),
    ]
}

/// Northwind: Starred with a channel and a quiet group message, then the built-ins.
fn second() -> Vec<DemoSection> {
    vec![
        ("LNWLSTAR", "", SectionKind::Stars, &["CNWLREL", "GNWLKEPT"]),
        ("LNWLCHAN", "", SectionKind::Channels, &[]),
        ("LNWLDMS", "", SectionKind::DirectMessages, &[]),
    ]
}

pub(crate) struct DemoSections {
    list: Mutex<Vec<ChannelSection>>,
    created: AtomicUsize,
}

impl DemoSections {
    /// The sections of demo team `team_id`.
    pub fn new(team_id: &str) -> Self {
        let plan = if team_id == crate::demo::MAIN.team_id {
            main()
        } else {
            second()
        };
        let ids: Vec<&str> = plan.iter().map(|s| s.0).collect();
        let list = plan
            .iter()
            .enumerate()
            .map(|(i, (id, name, kind, channels))| ChannelSection {
                id: (*id).into(),
                name: (*name).into(),
                kind: kind.clone(),
                emoji: String::new(),
                next_id: ids.get(i + 1).map(|n| (*n).into()),
                last_updated: None,
                is_redacted: false,
                channel_ids: channels.iter().map(|c| (*c).into()).collect(),
            })
            .collect();
        DemoSections {
            list: Mutex::new(list),
            created: AtomicUsize::new(1),
        }
    }

    pub fn page(&self) -> SectionsPage {
        SectionsPage {
            sections: self.list.lock().unwrap().clone(),
            next_cursor: None,
        }
    }

    /// A new custom section before Channels.
    pub fn create(&self, name: &str, emoji: &str) -> String {
        let mut list = self.list.lock().unwrap();
        let id = format!("LDEMONEW{}", self.created.fetch_add(1, Ordering::Relaxed));
        let channels = list.iter().position(|s| s.kind == SectionKind::Channels);
        let next = channels.map(|i| list[i].id.clone());
        for s in list.iter_mut() {
            if s.next_id.is_some() && s.next_id == next {
                s.next_id = Some(id.clone());
            }
        }
        let rec = ChannelSection {
            id: id.clone(),
            name: name.into(),
            kind: SectionKind::Standard,
            emoji: emoji.into(),
            next_id: next,
            last_updated: None,
            is_redacted: false,
            channel_ids: Vec::new(),
        };
        let at = channels.unwrap_or(list.len());
        list.insert(at, rec);
        id
    }

    pub fn rename(&self, id: &str, name: &str, emoji: &str) {
        if let Some(s) = self.list.lock().unwrap().iter_mut().find(|s| s.id == id) {
            s.name = name.into();
            s.emoji = emoji.into();
        }
    }

    pub fn delete(&self, id: &str) {
        let mut list = self.list.lock().unwrap();
        let Some(i) = list.iter().position(|s| s.id == id) else {
            return;
        };
        let gone = list.remove(i);
        for s in list.iter_mut() {
            if s.next_id.as_deref() == Some(id) {
                s.next_id = gone.next_id.clone();
            }
        }
    }

    /// `stars.add` / `stars.remove`: in or out of the Starred section.
    pub fn set_star(&self, channel: &str, on: bool) {
        let mut list = self.list.lock().unwrap();
        if let Some(s) = list.iter_mut().find(|s| s.kind == SectionKind::Stars) {
            s.channel_ids.retain(|c| c != channel);
            if on {
                s.channel_ids.push(channel.into());
            }
        }
    }

    pub fn move_channels(
        &self,
        insert: &[(String, Vec<String>)],
        remove: &[(String, Vec<String>)],
    ) {
        let mut list = self.list.lock().unwrap();
        for (section, channels) in remove {
            if let Some(s) = list.iter_mut().find(|s| s.id == *section) {
                s.channel_ids.retain(|c| !channels.contains(c));
            }
        }
        for (section, channels) in insert {
            if let Some(s) = list.iter_mut().find(|s| s.id == *section) {
                for c in channels {
                    if !s.channel_ids.contains(c) {
                        s.channel_ids.push(c.clone());
                    }
                }
            }
        }
    }
}
