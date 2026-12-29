//! `auth.test`, `client.userBoot` and the conversations in it.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use url::Url;

use super::value::{
    bool_at, flag_at, latest_at, need_list, need_obj, need_str, needed, str_at, strs_at, whole_list,
};
use super::{User, prefs};
use crate::decode::{Read, deserialize_by_reading};

deserialize_by_reading!(AuthTest, UserBoot);

/// `auth.test`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthTest {
    pub user_id: String,
    pub team_id: String,
    /// Team name, empty when Slack does not say.
    pub team: String,
    /// Team URL, such as `https://example.slack.com/`. The API base is `<url>api/`.
    pub url: Url,
    /// Own user name (handle).
    pub user: Option<String>,
}

impl Read for AuthTest {
    const NEEDS: &'static str = "user, team or team URL";

    fn read(v: &Value) -> Option<Self> {
        let url = str_at(v, "url").and_then(|u| Url::parse(&u).ok());
        Some(Self {
            user_id: need_str(v, "user_id")?,
            team_id: need_str(v, "team_id")?,
            team: str_at(v, "team").unwrap_or_default(),
            url: needed(v, "url", "a URL", url)?,
            user: str_at(v, "user"),
        })
    }
}

/// `client.userBoot`: the signed-in user, the team and the conversations the
/// web client starts with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserBoot {
    pub self_user: User,
    pub team: Team,
    /// Public and private channels, without group DMs.
    pub channels: Vec<Conversation>,
    pub ims: Vec<Conversation>,
    /// Group DMs.
    pub mpims: Vec<Conversation>,
    /// Ids of DMs and group DMs that are open in the sidebar.
    pub is_open: Vec<String>,
    /// Muted conversation ids by the pref that lists them (`muted_channels`,
    /// `all_notifications_prefs`), each sorted. Shapes unprobed: anything unreadable is skipped.
    pub muted: BTreeMap<String, Vec<String>>,
    /// The `channel_sort` pref (`default`, `recent`, ...) from either prefs object; `None`
    /// when absent.
    pub channel_sort: Option<String>,
    /// The `sidebar_behavior` pref, the same way. Values unprobed.
    pub sidebar_behavior: Option<String>,
    /// The Enterprise Grid org id (`E...`) on Grid, from the team, `self` or the top level.
    pub enterprise_id: Option<String>,
    /// The notification prefs ([`super::NOTIFY_PREFS`]) as Slack sent them, `self`'s winning over the
    /// top level's.
    pub notify_prefs: serde_json::Map<String, serde_json::Value>,
}

impl UserBoot {
    /// The id edge API paths are scoped by: the enterprise id on Grid, else the team id.
    pub fn edge_scope_id(&self) -> &str {
        self.enterprise_id.as_deref().unwrap_or(&self.team.id)
    }

    /// Channels, DMs and group DMs together.
    pub fn all(&self) -> impl Iterator<Item = &Conversation> {
        self.channels.iter().chain(&self.ims).chain(&self.mpims)
    }

    /// Every muted conversation id, sorted, whichever pref lists it.
    pub fn muted_ids(&self) -> Vec<String> {
        let all: BTreeSet<&String> = self.muted.values().flatten().collect();
        all.into_iter().cloned().collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Team {
    pub id: String,
    /// The domain when Slack sends no name, else empty.
    pub name: String,
    pub domain: Option<String>,
    pub url: Option<String>,
    /// Team icon URL: `icon.image_132`, else `icon.image_68`. `None` when neither is set.
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ConversationKind {
    /// Public or private channel.
    Channel,
    /// Direct message with one user.
    Im,
    /// Group direct message.
    Mpim,
}

/// A channel, DM or group DM from `client.userBoot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversation {
    pub id: String,
    /// Channel name. Empty for DMs. A group DM's given name, else Slack's `mpdm-...` handle.
    pub name: String,
    pub kind: ConversationKind,
    pub is_private: bool,
    pub is_archived: bool,
    /// Always true for DMs. Real userBoot channels omit it: they are all the user's.
    pub is_member: bool,
    /// The conversation's own open flag, when Slack sends one (DMs do).
    pub is_open: Option<bool>,
    /// `is_general`: the workspace's general channel, whatever its name. `None` when absent
    /// (DMs).
    pub is_general: Option<bool>,
    /// The other user of a DM.
    pub user: Option<String>,
    /// Members of a group DM, self included. Usually empty for channels.
    pub members: Vec<String>,
    /// Latest message ts. wee-slack reports this as unreliable in
    /// `client.userBoot`; prefer [`super::ConversationCounts::latest`].
    pub latest: Option<String>,
    pub last_read: Option<String>,
}

impl Read for UserBoot {
    const NEEDS: &'static str = "user, team id or channels";

    fn read(v: &Value) -> Option<Self> {
        let me = need_obj(v, "self")?;
        let team = v.get("team").unwrap_or(&Value::Null);
        let part = |v: &'_ Value| v.get("prefs").cloned().unwrap_or_default();
        let prefs = [&part(v), &part(me)];
        let pref = |name: &str| prefs.into_iter().find_map(|p| str_at(p, name));
        let (mpims, channels) = need_list(v, "channels", Conversation::channel)?
            .into_iter()
            .partition(|c| c.kind == ConversationKind::Mpim);
        let on_grid = |v: &Value| str_at(v, "enterprise_id");
        Some(Self {
            self_user: User::read(me)?,
            team: Team::read(team, me)?,
            channels,
            ims: whole_list(v, "ims", Conversation::im)?,
            mpims,
            is_open: strs_at(v, "is_open"),
            muted: prefs::muted_from_prefs(prefs),
            channel_sort: pref("channel_sort"),
            sidebar_behavior: pref("sidebar_behavior"),
            enterprise_id: on_grid(v)
                .or_else(|| on_grid(team))
                .or_else(|| on_grid(me.get("enterprise_user")?)),
            notify_prefs: prefs::notify_prefs(prefs),
        })
    }
}

impl Team {
    /// The `team` object. The signed-in user `me` names the team too.
    fn read(v: &Value, me: &Value) -> Option<Self> {
        let domain = str_at(v, "domain");
        let icon = v.get("icon").unwrap_or(&Value::Null);
        let id = str_at(v, "id").or_else(|| str_at(me, "team_id"));
        Some(Self {
            id: needed(v, "id", "text", id)?,
            name: (str_at(v, "name").or_else(|| domain.clone())).unwrap_or_default(),
            domain,
            url: str_at(v, "url"),
            icon: str_at(icon, "image_132").or_else(|| str_at(icon, "image_68")),
        })
    }
}

/// A conversation object from a realtime event (`channel_joined`, `group_joined`).
/// `None` when it lacks an id.
pub(crate) fn conversation_from_event(v: &Value) -> Option<Conversation> {
    if bool_at(v, "is_im") {
        Conversation::im(v)
    } else {
        Conversation::channel(v)
    }
}

/// Whether a group DM's `name` was given to it: not blank and not Slack's `mpdm-` handle.
pub fn is_custom_group_name(name: &str) -> bool {
    !name.trim().is_empty() && !name.starts_with("mpdm-")
}

/// A conversation's `name`. A group DM's custom name comes first, from whichever field has
/// one; without it `name` is Slack's `mpdm-` handle. No custom name field was ever recorded, so
/// all three are read.
pub(crate) fn conversation_name(v: &Value, is_mpim: bool) -> String {
    let given = || {
        [
            str_at(v, "name"),
            str_at(v, "name_normalized"),
            v.get("properties").and_then(|p| str_at(p, "name")),
        ]
        .into_iter()
        .flatten()
        .find(|name| is_custom_group_name(name))
    };
    is_mpim
        .then(given)
        .flatten()
        .or_else(|| str_at(v, "name"))
        .unwrap_or_default()
}

impl Conversation {
    /// A channel or group DM.
    fn channel(v: &Value) -> Option<Self> {
        let is_mpim = bool_at(v, "is_mpim");
        Some(Self {
            id: need_str(v, "id")?,
            name: conversation_name(v, is_mpim),
            kind: if is_mpim {
                ConversationKind::Mpim
            } else {
                ConversationKind::Channel
            },
            is_private: bool_at(v, "is_private") || is_mpim,
            is_archived: bool_at(v, "is_archived"),
            // Absent in a real userBoot, whose channels are all the user's.
            is_member: flag_at(v, "is_member").unwrap_or(true),
            is_open: flag_at(v, "is_open"),
            is_general: flag_at(v, "is_general"),
            user: None,
            members: strs_at(v, "members"),
            latest: latest_at(v, "latest"),
            last_read: latest_at(v, "last_read"),
        })
    }

    fn im(v: &Value) -> Option<Self> {
        Some(Self {
            id: need_str(v, "id")?,
            name: String::new(),
            kind: ConversationKind::Im,
            is_private: true,
            is_archived: bool_at(v, "is_archived"),
            is_member: true,
            is_open: flag_at(v, "is_open"),
            is_general: None,
            user: str_at(v, "user"),
            members: Vec::new(),
            latest: latest_at(v, "latest"),
            last_read: latest_at(v, "last_read"),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::conversation_name;

    #[test]
    fn a_group_dms_custom_name_is_read_from_any_field() {
        let handle = "mpdm-ann--bob-1";
        for v in [
            json!({"name": "Crew", "name_normalized": "crew"}),
            json!({"name": handle, "name_normalized": "Crew"}),
            json!({"name": handle, "properties": {"name": "Crew"}}),
            json!({"name": "  ", "name_normalized": 3, "properties": {"name": "Crew"}}),
        ] {
            assert_eq!(conversation_name(&v, true), "Crew", "{v}");
        }
        // Without one, `name` stands, whatever the other fields hold.
        for v in [
            json!({"name": handle, "name_normalized": handle, "properties": {"name": " "}}),
            json!({"name": handle, "properties": []}),
            json!({"name": handle, "properties": {"name": 7}}),
            json!({"name": handle, "properties": "Crew"}),
        ] {
            assert_eq!(conversation_name(&v, true), handle, "{v}");
        }
        // A channel is its `name` alone.
        let v = json!({"name": "general", "properties": {"name": "Crew"}});
        assert_eq!(conversation_name(&v, false), "general");
    }
}
