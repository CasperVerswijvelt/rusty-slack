//! `Model` methods: the composer lists' data (phase 8 T4).

use super::*;
use crate::autocomplete::{AcChannel, AcData, AcGroup, AcPerson, all_commands};
use crate::slash::LoadedCommands;
use crate::status::StatusChip;

/// What the last [`AcData`] was built for; another key builds it again.
#[derive(Default, PartialEq)]
struct AcKey {
    display: u64,
    /// [`People::built`].
    people: u64,
    names: u64,
    emoji: u64,
    groups: u64,
    commands: (u64, bool),
    presence: u64,
    /// [`Model::status_key`]: changes when a status ends.
    status: (u64, i64),
    browse: u64,
    selected: Option<String>,
    member_set: MemberSet,
    skin_tone: Option<u8>,
    frequent: Arc<Vec<String>>,
    /// The open channel is the workspace's general channel (known once its facts load).
    general: bool,
}

/// What all people and statuses depend on besides the users themselves.
#[derive(Clone, PartialEq)]
struct PeopleKey {
    display: u64,
    selected: Option<String>,
    member_set: MemberSet,
    emoji: u64,
    status: (u64, i64),
}

/// [`Model::ac_members`], owned.
type MemberSet = Option<Arc<HashSet<String>>>;

/// What the member set is read from; while it stays, the set is not read again.
#[derive(PartialEq)]
struct MembersOf {
    selected: Option<String>,
    /// How many messages the open conversation and thread hold: new authors are new members.
    messages: (usize, usize),
    /// People lists of channels read by the details.
    details: u64,
    users: u64,
    names: u64,
}

/// The people and their statuses. A changed user is set in place, unless they are you: every
/// status is worded in your time zone.
struct People {
    key: PeopleKey,
    /// The users' generation this is up to date with.
    users: u64,
    /// Numbers the builds and the changes that show.
    built: u64,
    people: Arc<Vec<Arc<AcPerson>>>,
    former: Arc<Vec<Arc<AcPerson>>>,
    statuses: Arc<HashMap<String, StatusChip>>,
}

/// People are listed by name.
fn order(p: &AcPerson) -> (String, String) {
    (p.name.to_lowercase(), p.id.clone())
}

impl People {
    /// Sets `u` as they are now, with their `status`.
    fn set(&mut self, u: &UserRecord, member: bool, form: NameForm, status: Option<StatusChip>) {
        let person = Arc::new(AcPerson::from_record(u, member, form));
        let mut shows = false;
        for (list, listed) in [
            (&mut self.people, !u.deleted),
            (&mut self.former, u.deleted),
        ] {
            let at = list.iter().position(|p| p.id == u.id);
            if at.map(|i| &list[i]) == listed.then_some(&person) {
                continue;
            }
            shows = true;
            let list = Arc::make_mut(list);
            if let Some(i) = at {
                list.remove(i);
            }
            if listed {
                let i = list.partition_point(|p| order(p) < order(&person));
                list.insert(i, person.clone());
            }
        }
        if self.statuses.get(&u.id) != status.as_ref() {
            shows = true;
            let statuses = Arc::make_mut(&mut self.statuses);
            match status {
                Some(s) => statuses.insert(u.id.clone(), s),
                None => statuses.remove(&u.id),
            };
        }
        self.built += u64::from(shows);
    }
}

#[derive(Default)]
pub(crate) struct AcCache {
    key: Option<AcKey>,
    data: Arc<AcData>,
    members: Option<(MembersOf, MemberSet)>,
    people: Option<People>,
}

impl Model {
    /// `/gif` is ours: the picker is on, and the workspace has no command of that name.
    pub fn runs_gif(&self) -> bool {
        self.gifs_allowed && crate::slash::find(&self.slash.commands, "gif").is_none()
    }

    /// Who is in the open conversation; the same `Arc` while the people are the same.
    fn member_set(&mut self) -> MemberSet {
        let of = MembersOf {
            selected: self.open.selected.clone(),
            messages: (
                self.open.messages.len(),
                self.open.thread.as_ref().map_or(0, |t| t.messages.len()),
            ),
            details: self.details.members_gen,
            users: self.users.generation,
            names: self.channel_names.1,
        };
        let was = match &self.open.ac_cache.members {
            // No set yet: the conversation may have its row by now.
            Some((k, set)) if *k == of && set.is_some() => return set.clone(),
            was => was.as_ref().and_then(|(_, set)| set.clone()),
        };
        let set = self.ac_members().map(|now| match was {
            Some(was) if was.len() == now.len() && now.iter().all(|u| was.contains(*u)) => was,
            _ => Arc::new(now.into_iter().map(String::from).collect()),
        });
        self.open.ac_cache.members = Some((of, set.clone()));
        set
    }

    /// The people as they are now, taken out of the cache.
    fn people(&mut self, member_set: MemberSet) -> People {
        let key = PeopleKey {
            display: self.display_gen,
            selected: self.open.selected.clone(),
            member_set,
            emoji: self.emoji_gen,
            status: self.status_key(self.users.tz.unwrap_or(chrono_tz::Tz::UTC)),
        };
        let users = self.users.generation;
        let old = self.open.ac_cache.people.take();
        let built = old.as_ref().map_or(0, |p| p.built);
        let old = match old.filter(|p| p.key == key) {
            Some(p) if p.users == users => return p,
            old => old,
        };
        let names = self.names();
        let form = self.display.names;
        let member = |u: &UserRecord| key.member_set.as_ref().is_some_and(|m| m.contains(&u.id));
        let status = |u: &UserRecord| names.status_of(u).filter(|_| !u.deleted);
        let me = self.self_id.as_deref();
        if let Some(mut p) = old
            && let Some(changed) = self.users.changed_since(p.users)
            && !changed.iter().any(|id| me == Some(*id))
        {
            for u in changed.iter().filter_map(|id| self.users.get(id)) {
                p.set(u, member(u), form, status(u));
            }
            p.users = users;
            return p;
        }
        let list = |deleted: bool| {
            let users = self.users.values().filter(|u| u.deleted == deleted);
            let mut list: Vec<_> = users
                .map(|u| Arc::new(AcPerson::from_record(u, member(u), form)))
                .collect();
            list.sort_by_cached_key(|p| order(p));
            Arc::new(list)
        };
        let statuses = self.users.values();
        let statuses = statuses.filter_map(|u| Some((u.id.clone(), status(u)?)));
        People {
            users,
            built: built + 1,
            people: list(false),
            former: list(true),
            statuses: Arc::new(statuses.collect()),
            key,
        }
    }

    /// The emoji you use most changed: the counts, Slack's list or the custom emoji.
    pub(crate) fn rank_emoji(&mut self) {
        self.ranking
            .rank(&self.emoji_use, &self.quick_reactions, &self.emoji);
    }

    /// A load or a sync: the one-click buttons take the new order. Whether it changed them.
    pub(crate) fn rank_buttons(&mut self) -> bool {
        self.ranking
            .hold(&self.emoji_use, &self.quick_reactions, &self.emoji)
    }

    /// The lists' data, built again only when what it holds changed.
    pub fn ac_data(&mut self) -> Arc<AcData> {
        let member_set = self.member_set();
        let frequent = self.ranking.names.clone();
        let in_general = self
            .open
            .selected
            .as_deref()
            .and_then(|id| self.details.facts.get(id))
            .is_some_and(|f| f.general);
        let people = self.people(member_set.clone());
        let key = AcKey {
            display: self.display_gen,
            people: people.built,
            names: self.channel_names.1,
            emoji: self.emoji_gen,
            groups: self.groups_gen,
            commands: (self.slash.commands_gen, self.gifs_allowed),
            presence: self.presence_gen,
            status: self.status_key(self.users.tz.unwrap_or(chrono_tz::Tz::UTC)),
            browse: self.channels.generation(),
            selected: self.open.selected.clone(),
            member_set,
            skin_tone: self.tone(),
            frequent: frequent.clone(),
            general: in_general,
        };
        if self.open.ac_cache.key.as_ref() == Some(&key) {
            self.open.ac_cache.people = Some(people);
            return self.open.ac_cache.data.clone();
        }
        let data = AcData {
            people: people.people.clone(),
            former_people: people.former.clone(),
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
            statuses: people.statuses.clone(),
            custom_emoji: self.emoji.clone(),
            frequent_emoji: key.frequent.to_vec(),
            skin_tone: self.tone(),
            in_general,
            members_known: key.member_set.is_some(),
        };
        let data = Arc::new(data);
        self.open.ac_cache.people = Some(people);
        self.open.ac_cache.key = Some(key);
        self.open.ac_cache.data = data.clone();
        data
    }

    /// Who is in the open conversation as far as the client knows: a DM's two, a group DM's
    /// members, and for a channel you and everyone who posted in what is loaded. `None` when
    /// the conversation is not one of the sidebar's.
    fn ac_members(&self) -> Option<HashSet<&str>> {
        let id = self.open.selected.as_deref()?;
        let conv = self.convs.iter().find(|c| c.id == id)?;
        let mut set: HashSet<&str> = self.self_id.as_deref().into_iter().collect();
        match conv.kind {
            ConversationKind::Im => set.extend(conv.dm_peer.as_deref()),
            ConversationKind::Mpim => set.extend(conv.mpim_members.iter().map(String::as_str)),
            ConversationKind::Channel => {
                let thread = self.open.thread.iter().filter(|t| t.channel == id);
                let thread = thread.flat_map(|t| t.messages.iter());
                set.extend(
                    self.open
                        .messages
                        .iter()
                        .chain(thread)
                        .filter_map(|m| m.user.as_deref()),
                );
                // The people the details loaded count too, though nobody posted.
                if let Some(list) = self.details.facts.get(id).and_then(|f| f.members.as_ref()) {
                    set.extend(list.iter().map(String::as_str));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Thread, insert_sorted};

    fn rec(n: u32, user: &str) -> MessageRecord {
        let message = slack_api::Message {
            ts: format!("{n}.000100"),
            user: Some(user.into()),
            ..Default::default()
        };
        crate::sync::records("C1", vec![message]).remove(0)
    }

    fn open_channel() -> Model {
        let mut m = Model::default();
        for id in ["U1", "U2", "U3"] {
            let user = UserRecord {
                id: id.into(),
                name: id.into(),
                ..Default::default()
            };
            m.users.insert(id.into(), user);
        }
        m.convs = vec![ConversationRecord {
            id: "C1".into(),
            name: "general".into(),
            kind: ConversationKind::Channel,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: Vec::new(),
            last_read: None,
        }];
        m.open("C1".into(), vec![rec(1, "U1")], false);
        m
    }

    fn members(data: &AcData) -> Vec<&str> {
        let people = data.people.iter().filter(|p| p.member);
        people.map(|p| p.id.as_str()).collect()
    }

    #[test]
    fn only_a_new_author_builds_the_lists_again() {
        let mut m = open_channel();
        let first = m.ac_data();
        insert_sorted(&mut m.open.messages, rec(2, "U1"));
        assert!(Arc::ptr_eq(&first, &m.ac_data()));
        insert_sorted(&mut m.open.messages, rec(3, "U2"));
        let next = m.ac_data();
        assert!(!Arc::ptr_eq(&first, &next));
        assert_eq!(members(&next), ["U1", "U2"]);
    }

    #[test]
    fn a_channel_made_private_elsewhere_builds_the_list_again() {
        let mut m = open_channel();
        m.view(chrono_tz::Tz::UTC);
        assert!(!m.ac_data().channels[0].private);
        // As a full sync does: the list is replaced, the name stays.
        m.convs[0].is_private = true;
        m.view(chrono_tz::Tz::UTC);
        assert!(m.ac_data().channels[0].private);
    }

    #[test]
    fn a_thread_reply_counts_as_a_message() {
        let mut m = open_channel();
        m.open.thread = Some(Thread {
            channel: "C1".into(),
            root_ts: "1.000100".into(),
            messages: Default::default(),
            complete: true,
            counted: Default::default(),
        });
        let first = m.ac_data();
        let thread = m.open.thread.as_mut().unwrap();
        insert_sorted(&mut thread.messages, rec(2, "U1"));
        assert!(Arc::ptr_eq(&first, &m.ac_data()));
        let thread = m.open.thread.as_mut().unwrap();
        insert_sorted(&mut thread.messages, rec(3, "U3"));
        assert_eq!(members(&m.ac_data()), ["U1", "U3"]);
    }
}
