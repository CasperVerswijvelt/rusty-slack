//! The demo's conversation details (T8): `conversations.info`, the people, two apps, the
//! permissions you have, and the edits (topic, description, rename, archive, invite, kick).
//! Edits live in memory; a rename also changes the demo store so a sync keeps the name.

use super::channels::{info, outside, slack, starts_archived, unjoined, visit};
use super::*;
use crate::channel_admin::Posting;
use slack_api::{ConversationInfo, ConversationNote};

/// When a channel without a date of its own was made: 2025-05-17 12:00 UTC.
const CREATED: i64 = 1_747_483_200;

/// What a channel's details changed from the generated data.
#[derive(Default)]
struct Edits {
    topic: Option<String>,
    purpose: Option<String>,
    /// `None` while it is as the demo started.
    archived: Option<bool>,
    posting: Option<Posting>,
    added: Vec<String>,
    removed: Vec<String>,
}

#[derive(Default)]
pub(crate) struct DemoDetails {
    edits: Mutex<HashMap<String, Edits>>,
}

impl DemoDetails {
    fn edit<T>(&self, channel: &str, f: impl FnOnce(&mut Edits) -> T) -> T {
        f(self
            .edits
            .lock()
            .unwrap()
            .entry(channel.into())
            .or_default())
    }
}

/// The two apps every demo channel has.
fn apps() -> Vec<slack_api::User> {
    let app = |id: &str, name: &str, tagline: &str| slack_api::User {
        id: id.into(),
        name: name.to_lowercase(),
        real_name: Some(name.into()),
        title: Some(tagline.into()),
        is_bot: true,
        ..Default::default()
    };
    vec![
        app(
            "UDEMOAPP1",
            "GitHub",
            "Pull requests, issues and deploys in your channel",
        ),
        app("UDEMOAPP2", "Giphy", "Search for the perfect GIF"),
    ]
}

impl DemoSource {
    fn channel_record(&self, channel: &str) -> slack_api::Result<ConversationRecord> {
        let convs = self
            .store
            .lock()
            .unwrap()
            .conversations()
            .map_err(|_| slack("demo_store"))?;
        convs
            .into_iter()
            .find(|c| c.id == channel)
            .ok_or_else(|| slack("channel_not_found"))
    }

    pub(super) fn archived_demo(&self, channel: &str) -> bool {
        let edited = self.details.edit(channel, |e| e.archived);
        edited.unwrap_or_else(|| starts_archived(channel))
    }

    pub(super) fn info_demo(&self, channel: &str) -> slack_api::Result<ConversationInfo> {
        let joined = self.channel_record(channel);
        let member = joined.is_ok();
        let c = match joined {
            Ok(c) => c,
            Err(_) if unjoined(channel) => {
                let store = self.store.lock().unwrap();
                visit(&store, channel)?;
                let (name, private) = outside(channel);
                let mut c = conv(channel, name, ConversationKind::Channel);
                c.is_private = private;
                c
            }
            Err(e) => return Err(e),
        };
        let known = info(&c.id, &c.name, c.is_private, member);
        let created = known.created.unwrap_or(CREATED);
        let archived = self.archived_demo(channel);
        let (topic, purpose) = self
            .details
            .edit(channel, |e| (e.topic.clone(), e.purpose.clone()));
        let note = |value: String| ConversationNote {
            value,
            creator: Some(self.p.users[1].0.into()),
            last_set: Some(created + 60),
        };
        Ok(ConversationInfo {
            id: c.id.clone(),
            name: c.name.clone(),
            is_private: c.is_private,
            is_general: c.name == "general",
            is_archived: archived,
            is_member: Some(member),
            is_im: c.kind == ConversationKind::Im,
            is_mpim: c.kind == ConversationKind::Mpim,
            is_org_mandatory: false,
            is_starred: false,
            creator: Some(self.p.users[1].0.into()),
            user: c.dm_peer.clone(),
            created: Some(created),
            topic: note(topic.or(known.topic).unwrap_or_default()),
            purpose: note(purpose.unwrap_or_else(|| format!("A place to talk about {}", c.name))),
            num_members: Some(self.member_ids(channel).len() as u32),
        })
    }

    /// Everyone in a public channel, the first four in a private one; invites and removals
    /// applied.
    pub(super) fn member_ids(&self, channel: &str) -> Vec<String> {
        let private = self.channel_record(channel).is_ok_and(|c| c.is_private);
        let take = if private { 4 } else { usize::MAX };
        let mut ids: Vec<String> = self
            .p
            .users
            .iter()
            .take(take)
            .map(|u| u.0.to_string())
            .collect();
        self.details.edit(channel, |e| {
            for id in &e.added {
                if !ids.contains(id) {
                    ids.push(id.clone());
                }
            }
            ids.retain(|id| !e.removed.contains(id));
        });
        ids
    }

    pub(super) fn apps_demo(&self) -> Vec<slack_api::User> {
        apps()
    }

    pub(super) fn set_note_demo(
        &self,
        channel: &str,
        text: &str,
        purpose: bool,
    ) -> slack_api::Result<()> {
        self.channel_record(channel)?;
        self.details.edit(channel, |e| {
            let slot = if purpose {
                &mut e.purpose
            } else {
                &mut e.topic
            };
            *slot = Some(text.into());
        });
        Ok(())
    }

    pub(super) fn rename_demo(&self, channel: &str, name: &str) -> slack_api::Result<String> {
        let store = self.store.lock().unwrap();
        let mut convs = store.conversations().map_err(|_| slack("demo_store"))?;
        if convs.iter().any(|c| c.name == name && c.id != channel) {
            return Err(slack("name_taken"));
        }
        let c = convs
            .iter_mut()
            .find(|c| c.id == channel)
            .ok_or_else(|| slack("channel_not_found"))?;
        c.name = name.into();
        store
            .replace_conversations(&convs)
            .map_err(|_| slack("demo_store"))?;
        Ok(name.into())
    }

    pub(super) fn archive_demo(&self, channel: &str) -> slack_api::Result<()> {
        let c = self.channel_record(channel)?;
        if c.name == "general" {
            return Err(slack("cant_archive_general"));
        }
        self.details.edit(channel, |e| e.archived = Some(true));
        Ok(())
    }

    /// You are in the channel afterwards, as Slack does it.
    pub(super) fn unarchive_demo(&self, channel: &str) -> slack_api::Result<()> {
        if !self.archived_demo(channel) {
            return Err(slack("not_archived"));
        }
        self.channels.join(&self.store.lock().unwrap(), channel)?;
        self.details.edit(channel, |e| e.archived = Some(false));
        Ok(())
    }

    pub(super) fn make_private_demo(&self, channel: &str) -> slack_api::Result<()> {
        let mut c = self.channel_record(channel)?;
        if c.name == "general" {
            return Err(slack("restricted_action"));
        }
        c.is_private = true;
        self.write(|s| s.put_conversations(&[c]))
    }

    pub(super) fn posting_demo(&self, channel: &str) -> Posting {
        self.details
            .edit(channel, |e| e.posting)
            .unwrap_or_default()
    }

    pub(super) fn set_posting_demo(&self, channel: &str, posting: Posting) {
        self.details.edit(channel, |e| e.posting = Some(posting));
    }

    pub(super) fn channel_list_demo(
        &self,
        listing: slack_api::ChannelListing,
    ) -> slack_api::Result<Vec<slack_api::ChannelInfo>> {
        let private = listing.private;
        let mut list = {
            let store = self.store.lock().unwrap();
            let mut list = self.channels.list(&store, private)?;
            if listing.archived {
                list.extend(self.channels.archived(&store, private)?);
            }
            list
        };
        for c in &mut list {
            c.is_archived = self.archived_demo(&c.id);
        }
        list.retain(|c| listing.archived || !c.is_archived);
        Ok(list)
    }

    pub(super) fn invite_demo(&self, channel: &str, users: &[String]) -> slack_api::Result<()> {
        self.channel_record(channel)?;
        let present = self.member_ids(channel);
        if users.iter().any(|u| present.contains(u)) {
            return Err(slack("already_in_channel"));
        }
        self.details.edit(channel, |e| {
            e.removed.retain(|u| !users.contains(u));
            e.added.extend(users.iter().cloned());
        });
        Ok(())
    }

    pub(super) fn kick_demo(&self, channel: &str, user: &str) -> slack_api::Result<()> {
        if user == self.p.self_id() {
            return Err(slack("cant_kick_self"));
        }
        self.channel_record(channel)?;
        self.details.edit(channel, |e| {
            e.added.retain(|u| u != user);
            e.removed.push(user.into());
        });
        Ok(())
    }
}
