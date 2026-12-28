//! Conversation details (phase 8 T8): what the details modal shows and the state behind it.
//! Facts about a conversation (topic, description, creator, archived, people) are kept in
//! memory per conversation once read, so the header topic and the composer lists use them
//! too. Slack calls and commands are in `sync/details.rs`.

mod members;
mod perms;
mod rename;

use crate::channel_admin::{Posting, PostingState, SettingRight};
use crate::media::MediaKey;
use crate::model::{Model, Names, Settled};
use crate::view::title;
use crate::view_sidebar::channel_row;
use slack_store::{ConversationKind, ConversationRecord};
use std::collections::HashMap;

pub(crate) use members::{
    app_row, id_rows, member_count, member_names, member_row, person_rows, record_row,
};
pub(crate) use perms::{PERMISSIONS, Slack, can_remove, rights};
pub(crate) use rename::rename_error;
pub use rename::{normalize_rename_name, validate_rename_name};

/// Something that loads: its rows, or the line to show when the load failed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Loadable<T> {
    #[default]
    Loading,
    Ready(T),
    Failed(String),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DetailsTab {
    #[default]
    About,
    Members,
    Integrations,
    Settings,
}

/// A person in the Members tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemberRow {
    pub user: String,
    /// By the picked name form; the id until the person is known.
    pub name: String,
    /// The line under `name`: the other name, empty when there is none.
    pub second_name: String,
    pub avatar: Option<MediaKey>,
    pub presence: Option<crate::Presence>,
    pub status: Option<crate::StatusChip>,
    pub is_self: bool,
    /// "Remove from channel" is offered (D5).
    pub can_remove: bool,
}

/// An app in the Integrations tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppRow {
    pub name: String,
    pub icon: Option<MediaKey>,
    pub tagline: String,
}

pub use crate::notify_prefs::ChannelBell;

/// The other person of a direct message, for the modal's header and About.
#[derive(Debug, Clone, PartialEq)]
pub struct DmPeer {
    pub user: String,
    pub avatar: Option<MediaKey>,
    pub presence: Option<crate::Presence>,
    /// "10:42 local time"; empty while the zone is unknown.
    pub local_time_label: String,
}

/// The open details modal.
#[derive(Debug, Clone, PartialEq)]
pub struct DetailsView {
    pub conversation: String,
    pub tab: DetailsTab,
    /// `#name`, the person for a DM, the people for a group DM.
    pub title: String,
    pub is_private: bool,
    /// A direct message or a group DM: no rename, archive, leave or topic.
    pub is_dm: bool,
    pub is_archived: bool,
    /// The facts and permissions are read; until then the `can_*` flags are false.
    pub loaded: bool,
    pub topic: String,
    pub description: String,
    /// Who made the channel and when ("May 17, 2026"); `None` until both are known.
    pub created_by: Option<(String, String)>,
    /// The people matching [`DetailsView::member_query`]: you first, then by name.
    pub members: Loadable<Vec<MemberRow>>,
    pub member_query: String,
    /// What "Copy member names" copies; `None` while the list loads and names are looked up.
    pub copy_names: Option<MemberNames>,
    /// The channel's people, whatever the query.
    pub member_count: u32,
    pub integrations: Loadable<Vec<AppRow>>,
    pub can_rename: bool,
    pub can_archive: bool,
    pub can_unarchive: bool,
    /// The unarchive runs.
    pub unarchiving: bool,
    pub can_leave: bool,
    pub can_edit_topic: bool,
    /// "Add people" in the Members tab: not in a DM, not in an archived channel.
    pub can_invite: bool,
    /// "Change to a private channel".
    pub make_private: SettingRight,
    /// Editing the posting permissions.
    pub edit_posting: SettingRight,
    /// Who may post; `None` until read, and while this app cannot read it.
    pub posting: Option<Posting>,
    pub notify: ChannelBell,
    /// A one-to-one DM's other person; `None` for a channel and a group DM.
    pub peer: Option<DmPeer>,
    /// A line to show in the modal: the rename refusal, or a failed load.
    pub error: Option<String>,
}

/// The member list as text, with what to say once it is on the clipboard.
#[derive(Debug, Clone, PartialEq)]
pub struct MemberNames {
    pub text: String,
    pub toast: String,
}

/// What the client knows about a conversation from `conversations.info`, its people and the
/// live events since.
#[derive(Debug, Clone, Default)]
pub(crate) struct Facts {
    pub topic: String,
    pub purpose: String,
    pub creator: Option<String>,
    /// Unix seconds.
    pub created: Option<i64>,
    pub private: bool,
    pub general: bool,
    pub archived: bool,
    pub org_mandatory: bool,
    /// Slack's answer for what you may do; `None` until read, or when it could not be.
    pub slack: Option<Slack>,
    /// You are in it; `None` until Slack said.
    pub member: Option<bool>,
    pub count: u32,
    /// The people ids once loaded.
    pub members: Option<Vec<String>>,
    /// When `members` was last read whole; `None` for a cut or possibly outdated list.
    pub complete_at: Option<tokio::time::Instant>,
    /// The last load stopped before the list did.
    pub cut: bool,
    /// When the member check last asked for the list.
    pub asked_at: Option<tokio::time::Instant>,
    /// The last member check could not read the list.
    pub check_failed: bool,
    /// Moves with every change of membership: a load it crosses is not whole.
    pub changes: u64,
    /// When Slack last took a topic or description from here ([`crate::model::LocalChanges::now`]).
    pub noted: u64,
}

/// The modal's own state.
pub(crate) struct Open {
    pub conversation: String,
    pub tab: DetailsTab,
    /// Tells this open from an earlier one: a late answer is dropped.
    pub seq: u64,
    pub info_done: bool,
    pub perms_done: bool,
    pub members: Loadable<()>,
    pub members_asked: bool,
    /// The members without a name were looked up, found or not.
    pub named: bool,
    pub apps: Loadable<Vec<AppRow>>,
    pub apps_asked: bool,
    pub query: String,
    pub error: Option<String>,
}

#[derive(Default)]
pub(crate) struct Details {
    /// Topics and descriptions on their way.
    pub notes: crate::in_turn::InTurn<crate::sync::NoteOf, crate::sync::Note>,
    /// Channels whose `conversations.info` failed: no member list is on its way for them.
    pub info_failed: std::collections::HashSet<String>,
    pub facts: HashMap<String, Facts>,
    /// What changed here since the start, which an older read does not know.
    pub settled: HashMap<String, Settled>,
    /// Channels archived since the start, or so at a sync: their rows are gone, and the
    /// browser's lists may never have been loaded.
    pub archived_infos: HashMap<String, slack_api::ChannelInfo>,
    /// The posting permissions, by channel.
    pub posting: HashMap<String, PostingState>,
    pub open: Option<Open>,
    /// Bumped when a people list changes (the composer lists draw from it).
    pub members_gen: u64,
    /// The member check's invite.
    pub invite: crate::AbsentInvite,
    seq: u64,
}

impl DetailsView {
    /// The title beside its glyph: a private channel's lock stands for the "#".
    pub fn heading(&self) -> &str {
        match self.is_private {
            true => self.title.trim_start_matches('#'),
            false => &self.title,
        }
    }
}

impl Details {
    /// Opens the modal on `tab`; the number tells this open from the next.
    pub fn begin(&mut self, conversation: &str, tab: DetailsTab, dm: bool) -> u64 {
        self.seq += 1;
        self.open = Some(Open {
            conversation: conversation.into(),
            tab,
            seq: self.seq,
            info_done: dm,
            perms_done: dm,
            members: Loadable::Loading,
            members_asked: false,
            named: false,
            apps: Loadable::Loading,
            apps_asked: false,
            query: String::new(),
            error: None,
        });
        self.seq
    }

    pub fn open_for(&mut self, conversation: &str, seq: u64) -> Option<&mut Open> {
        self.open
            .as_mut()
            .filter(|o| o.conversation == conversation && o.seq == seq)
    }

    pub fn open_on(&mut self, conversation: &str) -> Option<&mut Open> {
        self.open
            .as_mut()
            .filter(|o| o.conversation == conversation)
    }

    /// The lookup of the names of `conversation`'s members ended.
    pub fn members_named(&mut self, conversation: &str) {
        if let Some(o) = self.open_on(conversation) {
            o.named = true;
        }
    }

    /// The people ids are known: the list is ready and the count is its length. `complete`
    /// when nothing was left out.
    pub fn set_members(&mut self, conversation: &str, ids: Vec<String>, complete: bool) {
        let f = self.facts.entry(conversation.into()).or_default();
        f.complete_at = complete.then(tokio::time::Instant::now);
        f.cut &= !complete;
        f.count = ids.len() as u32;
        f.members = Some(ids);
        self.members_gen += 1;
        if let Some(o) = self.open_on(conversation) {
            o.members = Loadable::Ready(());
        }
    }

    /// Adds `ids` to a known list (and the count). A list not loaded stays as it is.
    pub fn add_members(&mut self, conversation: &str, ids: &[String]) -> bool {
        let Some(f) = self.facts.get_mut(conversation) else {
            return false;
        };
        f.changes += 1;
        let Some(list) = f.members.as_mut() else {
            return false;
        };
        let before = list.len();
        for id in ids {
            if !list.contains(id) {
                list.push(id.clone());
            }
        }
        f.count = list.len() as u32;
        let changed = list.len() != before;
        self.members_gen += u64::from(changed);
        changed
    }

    /// Removes `id` from a known list (and the count); false when it was not in it.
    pub fn remove_member(&mut self, conversation: &str, id: &str) -> bool {
        let Some(f) = self.facts.get_mut(conversation) else {
            return false;
        };
        f.changes += 1;
        let Some(list) = f.members.as_mut() else {
            return false;
        };
        let Some(at) = list.iter().position(|u| u == id) else {
            return false;
        };
        list.remove(at);
        f.count = list.len() as u32;
        self.members_gen += 1;
        true
    }

    /// A live join or leave. Without the list loaded only the count follows. Whether the view
    /// changed.
    pub fn member_event(&mut self, conversation: &str, id: &str, joined: bool) -> bool {
        let Some(f) = self.facts.get_mut(conversation) else {
            return false;
        };
        if f.members.is_none() {
            f.changes += 1;
            f.count = if joined {
                f.count + 1
            } else {
                f.count.saturating_sub(1)
            };
            return true;
        }
        if joined {
            self.add_members(conversation, &[id.to_string()])
        } else {
            self.remove_member(conversation, id)
        }
    }

    /// Events were missed (a reconnect): no list is trusted until it is read again.
    pub fn stale_members(&mut self) {
        for f in self.facts.values_mut() {
            f.complete_at = None;
            f.asked_at = None;
            f.changes += 1;
        }
    }

    /// The modal closes when `conversation` goes (left, or removed).
    pub fn close_for(&mut self, conversation: &str) {
        if self
            .open
            .as_ref()
            .is_some_and(|o| o.conversation == conversation)
        {
            self.open = None;
        }
    }
}

impl Open {
    /// Marks what the tab needs as asked: (members, apps). A failed load asks again.
    pub fn wants(&mut self) -> (bool, bool) {
        let members = self.tab == DetailsTab::Members
            && (!self.members_asked || matches!(self.members, Loadable::Failed(_)));
        let apps = self.tab == DetailsTab::Integrations
            && (!self.apps_asked || matches!(self.apps, Loadable::Failed(_)));
        if members {
            self.members_asked = true;
            self.members = Loadable::Loading;
            self.named = false;
        }
        if apps {
            self.apps_asked = true;
            self.apps = Loadable::Loading;
        }
        (members, apps)
    }
}

/// "May 17, 2026".
fn date_label(secs: i64, tz: chrono_tz::Tz) -> Option<String> {
    let at = chrono::DateTime::from_timestamp(secs, 0)?.with_timezone(&tz);
    Some(at.format("%B %-d, %Y").to_string())
}

impl Model {
    /// The conversation's record: the sidebar's, else the one visited without it.
    pub(crate) fn details_conv(&self, id: &str) -> Option<&ConversationRecord> {
        self.convs.iter().find(|c| c.id == id).or(self
            .open
            .window
            .visiting
            .as_ref()
            .filter(|v| v.id == id))
    }

    /// The open conversation's topic for the header; empty until known.
    pub(crate) fn channel_topic(&self) -> String {
        self.open
            .selected
            .as_deref()
            .and_then(|c| self.details.facts.get(c))
            .map(|f| f.topic.clone())
            .unwrap_or_default()
    }

    /// The open details modal, built for the present state.
    pub(crate) fn details_view(&self, tz: chrono_tz::Tz) -> Option<DetailsView> {
        let o = self.details.open.as_ref()?;
        let conv = self.details_conv(&o.conversation)?;
        let facts = self.details.facts.get(&o.conversation);
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        );
        let row = channel_row(conv, &names);
        let is_dm = conv.kind != ConversationKind::Channel;
        let is_private = conv.is_private || facts.is_some_and(|f| f.private);
        let loaded = o.info_done && o.perms_done;
        let me = self.self_id.as_deref().unwrap_or_default();
        let rights = match facts {
            Some(f) if loaded && !is_dm => rights(f, me, self.self_admin, self.switches),
            _ => Default::default(),
        };
        let facts_default = Facts::default();
        let f = facts.unwrap_or(&facts_default);
        let members = match &o.members {
            Loadable::Loading => Loadable::Loading,
            Loadable::Failed(e) => Loadable::Failed(e.clone()),
            Loadable::Ready(()) => {
                Loadable::Ready(person_rows(self, &names, f, is_dm, is_private, &o.query))
            }
        };
        let copy_names = match &members {
            Loadable::Ready(shown) if o.named => member_names(self, &names, f, shown, &o.query),
            _ => None,
        };
        let created_by = f
            .creator
            .as_deref()
            .zip(f.created)
            .and_then(|(who, at)| {
                let name = self
                    .users
                    .get(who)
                    .map(|u| names.form().of(u).to_string())?;
                Some((name, date_label(at, tz)?))
            })
            .filter(|_| !is_dm);
        let peer = conv
            .dm_peer
            .as_deref()
            .filter(|_| conv.kind == ConversationKind::Im)
            .map(|id| {
                let now = crate::saved::now_secs();
                let p = crate::profile::build(
                    id,
                    self.users.get(id),
                    now,
                    tz,
                    self.display.clock,
                    |n| self.emoji.resolve(n),
                );
                DmPeer {
                    user: id.to_string(),
                    avatar: p.avatar,
                    presence: self.presence.get(id).copied(),
                    local_time_label: p.local_time_label,
                }
            });
        Some(DetailsView {
            conversation: o.conversation.clone(),
            tab: o.tab,
            title: title(&row),
            is_private,
            is_dm,
            is_archived: f.archived,
            loaded,
            topic: f.topic.clone(),
            description: f.purpose.clone(),
            created_by,
            members,
            member_query: o.query.clone(),
            copy_names,
            member_count: f.count,
            integrations: o.apps.clone(),
            can_rename: rights.rename,
            can_archive: rights.archive,
            can_unarchive: rights.unarchive,
            unarchiving: self.channels.unarchiving.contains(&o.conversation),
            can_leave: rights.leave,
            can_edit_topic: rights.edit_topic,
            can_invite: rights.invite,
            make_private: rights.make_private,
            edit_posting: rights.posting,
            posting: (self.details.posting.get(&o.conversation)).and_then(|p| p.shown),
            notify: self.bell(&o.conversation, crate::saved::now_secs(), tz),
            peer,
            error: o.error.clone(),
        })
    }
}
