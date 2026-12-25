//! `Model` methods: the composer lists' data (phase 8 T4).

use super::*;
use crate::autocomplete::{AcChannel, AcData, AcGroup, AcPerson, all_commands};
use crate::slash::LoadedCommands;
use crate::status::StatusChip;

/// What the last [`AcData`] was built for; another key builds it again.
#[derive(Default, PartialEq)]
struct AcKey {
    display: u64,
    users: u64,
    names: u64,
    emoji: u64,
    groups: u64,
    commands: (u64, bool),
    presence: u64,
    /// [`Model::status_key`]: changes when a status ends.
    status: (u64, i64),
    browse: u64,
    selected: Option<String>,
    /// How many messages the open conversation and thread hold: new authors are new members.
    messages: (usize, usize),
    skin_tone: Option<u8>,
    frequent: Vec<String>,
    /// People lists of channels read by the details.
    members: u64,
    /// The open channel is the workspace's general channel (known once its facts load).
    general: bool,
}

/// The people and their statuses, rebuilt only for another user set, member set or status.
#[derive(Default, PartialEq)]
struct PeopleKey {
    display: u64,
    users: u64,
    selected: Option<String>,
    messages: (usize, usize),
    members: u64,
    emoji: u64,
    status: (u64, i64),
}

type People = Arc<Vec<AcPerson>>;
type Statuses = Arc<HashMap<String, StatusChip>>;

#[derive(Default)]
pub(crate) struct AcCache {
    key: Option<AcKey>,
    data: Arc<AcData>,
    people: Option<(PeopleKey, People, People, Statuses)>,
}

impl Model {
    /// `/gif` is ours: the picker is on, and the workspace has no command of that name.
    pub fn runs_gif(&self) -> bool {
        self.gifs_allowed && crate::slash::find(&self.slash.commands, "gif").is_none()
    }

    /// The lists' data, built again only when what it holds changed.
    pub fn ac_data(&mut self) -> Arc<AcData> {
        let thread_len = self.thread.as_ref().map_or(0, |t| t.messages.len());
        let messages = (self.messages.len(), thread_len);
        let frequent = if self.quick_reactions.is_empty() {
            crate::quick_reactions::DEFAULTS
                .iter()
                .map(|s| s.to_string())
                .collect()
        } else {
            self.quick_reactions.clone()
        };
        let in_general = self
            .selected
            .as_deref()
            .and_then(|id| self.details.facts.get(id))
            .is_some_and(|f| f.general);
        let key = AcKey {
            display: self.display_gen,
            users: self.users.generation,
            names: self.channel_names.1,
            emoji: self.emoji_gen,
            groups: self.groups_gen,
            commands: (self.slash.commands_gen, self.gifs_allowed),
            presence: self.presence_gen,
            status: self.status_key(self.users.tz.unwrap_or(chrono_tz::Tz::UTC)),
            browse: self.channels.generation(),
            selected: self.selected.clone(),
            messages,
            skin_tone: self.tone(),
            frequent: frequent.clone(),
            members: self.details.members_gen,
            general: in_general,
        };
        if self.ac_cache.key.as_ref() == Some(&key) {
            return self.ac_cache.data.clone();
        }
        let members = self.ac_members();
        let people_key = PeopleKey {
            display: key.display,
            users: key.users,
            selected: key.selected.clone(),
            messages,
            members: self.details.members_gen,
            emoji: key.emoji,
            status: key.status,
        };
        let (people, former_people, statuses) = match &self.ac_cache.people {
            Some((k, p, f, s)) if *k == people_key => (p.clone(), f.clone(), s.clone()),
            _ => {
                let (mut people, mut former) = (Vec::new(), Vec::new());
                let mut statuses = HashMap::new();
                let names = self.names();
                for u in self.users.values() {
                    let member = members.as_ref().is_some_and(|m| m.contains(&u.id));
                    let person = AcPerson::from_record(u, member, self.display.names);
                    if u.deleted {
                        former.push(person);
                    } else {
                        if let Some(c) = names.status_of(u) {
                            statuses.insert(u.id.clone(), c);
                        }
                        people.push(person);
                    }
                }
                people.sort_by(|a, b| {
                    (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id))
                });
                let (people, former) = (Arc::new(people), Arc::new(former));
                let statuses = Arc::new(statuses);
                let built = (people, former, statuses);
                self.ac_cache.people = Some((
                    people_key,
                    built.0.clone(),
                    built.1.clone(),
                    built.2.clone(),
                ));
                built
            }
        };
        let data = AcData {
            people,
            former_people,
            cached_names: self.cached_names.clone(),
            groups: self
                .groups
                .iter()
                .map(|g| AcGroup {
                    id: g.id.clone(),
                    handle: g.handle.clone(),
                    name: g.name.clone(),
                })
                .collect(),
            channels: self.ac_channels(),
            commands: all_commands(&LoadedCommands(&self.slash.commands), self.runs_gif()),
            presence: Arc::new(self.presence.clone()),
            statuses,
            custom_emoji: self.emoji.clone(),
            frequent_emoji: frequent,
            skin_tone: self.tone(),
            in_general,
            members_known: members.is_some(),
        };
        let data = Arc::new(data);
        self.ac_cache.key = Some(key);
        self.ac_cache.data = data.clone();
        data
    }

    /// Who is in the open conversation as far as the client knows: a DM's two, a group DM's
    /// members, and for a channel you and everyone who posted in what is loaded. `None` when
    /// the conversation is not one of the sidebar's.
    fn ac_members(&self) -> Option<HashSet<String>> {
        let id = self.selected.as_deref()?;
        let conv = self.convs.iter().find(|c| c.id == id)?;
        let mut set: HashSet<String> = self.self_id.iter().cloned().collect();
        match conv.kind {
            ConversationKind::Im => set.extend(conv.dm_peer.clone()),
            ConversationKind::Mpim => set.extend(conv.mpim_members.iter().cloned()),
            ConversationKind::Channel => {
                let thread = self.thread.iter().filter(|t| t.channel == id);
                let thread = thread.flat_map(|t| t.messages.iter());
                set.extend(
                    self.messages
                        .iter()
                        .chain(thread)
                        .filter_map(|m| m.user.clone()),
                );
                // The people the details loaded count too, though nobody posted.
                if let Some(list) = self.details.facts.get(id).and_then(|f| f.members.as_ref()) {
                    set.extend(list.iter().cloned());
                }
            }
        }
        Some(set)
    }

    /// The channels you are in, then the browser's list for the ones you are not.
    fn ac_channels(&self) -> Vec<AcChannel> {
        let mut out: Vec<AcChannel> = self
            .convs
            .iter()
            .filter(|c| c.kind == ConversationKind::Channel && !c.name.is_empty())
            .map(|c| AcChannel {
                id: c.id.clone(),
                name: c.name.clone(),
                private: c.is_private,
                member: true,
                archived: false,
            })
            .collect();
        let have: HashSet<String> = out.iter().map(|c| c.id.clone()).collect();
        // Of those only public, live ones: the browser's list also holds your private ones,
        // and one you left since it loaded is not offered.
        let listed = self.channels.list().unwrap_or_default().iter();
        for c in listed.filter(|c| !c.is_private && !c.is_archived) {
            if !have.contains(&c.id) && !c.name.is_empty() {
                out.push(AcChannel {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    private: c.is_private,
                    member: c.is_member,
                    archived: c.is_archived,
                });
            }
        }
        out
    }
}
