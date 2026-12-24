//! `auth.test`, `client.userBoot` and the conversations in it.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer};
use url::Url;

use super::{User, nullable, opt_ts, prefs, value};

/// `auth.test`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AuthTest {
    pub user_id: String,
    pub team_id: String,
    /// Team name.
    pub team: String,
    /// Team URL, such as `https://example.slack.com/`. The API base is `<url>api/`.
    pub url: Url,
    /// Own user name (handle).
    #[serde(default)]
    pub user: Option<String>,
}

/// `client.userBoot`: the signed-in user, the team and the conversations the
/// web client starts with.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "RawUserBoot")]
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

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Team {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default)]
    pub url: Option<String>,
    /// Team icon URL: `icon.image_132`, else `icon.image_68`. `None` when neither is set.
    #[serde(default, deserialize_with = "team_icon")]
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
    /// Channel name. Empty for DMs; group DMs carry Slack's `mpdm-...` name.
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

#[derive(Deserialize)]
struct RawUserBoot {
    #[serde(rename = "self")]
    self_user: SelfWithPrefs,
    #[serde(default)]
    prefs: serde_json::Value,
    team: TeamWithEnterprise,
    #[serde(default)]
    enterprise_id: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    channels: Vec<RawChannel>,
    #[serde(default, deserialize_with = "nullable")]
    ims: Vec<RawIm>,
    #[serde(default, deserialize_with = "nullable")]
    is_open: Vec<String>,
}

impl From<RawUserBoot> for UserBoot {
    fn from(raw: RawUserBoot) -> Self {
        let (mpims, channels) = raw
            .channels
            .into_iter()
            .map(Conversation::from)
            .partition(|c| c.kind == ConversationKind::Mpim);
        let enterprise_id = [
            raw.enterprise_id,
            raw.team.enterprise_id,
            raw.self_user.enterprise_id,
        ]
        .into_iter()
        .flatten()
        .find(|id| !id.is_empty());
        let pref = |name: &str| {
            [&raw.prefs, &raw.self_user.prefs]
                .into_iter()
                .find_map(|p| p.get(name)?.as_str().map(str::to_owned))
        };
        let (channel_sort, sidebar_behavior) = (pref("channel_sort"), pref("sidebar_behavior"));
        Self {
            self_user: raw.self_user.user,
            team: raw.team.team,
            channels,
            ims: raw.ims.into_iter().map(Conversation::from).collect(),
            mpims,
            is_open: raw.is_open,
            muted: prefs::muted_from_prefs([&raw.prefs, &raw.self_user.prefs]),
            channel_sort,
            sidebar_behavior,
            enterprise_id,
            notify_prefs: prefs::notify_prefs([&raw.prefs, &raw.self_user.prefs]),
        }
    }
}

/// The `self` object, its `prefs` and its `enterprise_user.enterprise_id`, if any.
struct SelfWithPrefs {
    user: User,
    prefs: serde_json::Value,
    enterprise_id: Option<String>,
}

impl<'de> Deserialize<'de> for SelfWithPrefs {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let mut value = serde_json::Value::deserialize(d)?;
        let prefs = value
            .get_mut("prefs")
            .map(serde_json::Value::take)
            .unwrap_or_default();
        let enterprise_id = value
            .get("enterprise_user")
            .and_then(|e| value::str_at(e, "enterprise_id"));
        let user = User::deserialize(value).map_err(serde::de::Error::custom)?;
        Ok(Self {
            user,
            prefs,
            enterprise_id,
        })
    }
}

/// The `team` object and its `enterprise_id`, if any.
struct TeamWithEnterprise {
    team: Team,
    enterprise_id: Option<String>,
}

impl<'de> Deserialize<'de> for TeamWithEnterprise {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(d)?;
        let enterprise_id = value::str_at(&value, "enterprise_id");
        let team = Team::deserialize(value).map_err(serde::de::Error::custom)?;
        Ok(Self {
            team,
            enterprise_id,
        })
    }
}

/// `icon.image_132`, else `icon.image_68`; empty strings and other shapes read as none.
fn team_icon<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let icon = serde_json::Value::deserialize(d)?;
    Ok(["image_132", "image_68"]
        .iter()
        .find_map(|key| icon.get(key)?.as_str().filter(|s| !s.is_empty()))
        .map(str::to_owned))
}

#[derive(Deserialize)]
struct RawChannel {
    id: String,
    #[serde(default, deserialize_with = "nullable")]
    name: String,
    #[serde(default, deserialize_with = "nullable")]
    is_mpim: bool,
    #[serde(default, deserialize_with = "nullable")]
    is_private: bool,
    #[serde(default, deserialize_with = "nullable")]
    is_archived: bool,
    /// Absent in a real userBoot, whose channels are all the user's.
    #[serde(default)]
    is_member: Option<bool>,
    #[serde(default)]
    is_open: Option<bool>,
    #[serde(default)]
    is_general: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    members: Vec<String>,
    #[serde(default, deserialize_with = "opt_ts")]
    latest: Option<String>,
    #[serde(default, deserialize_with = "opt_ts")]
    last_read: Option<String>,
}

impl From<RawChannel> for Conversation {
    fn from(raw: RawChannel) -> Self {
        Self {
            id: raw.id,
            name: raw.name,
            kind: if raw.is_mpim {
                ConversationKind::Mpim
            } else {
                ConversationKind::Channel
            },
            is_private: raw.is_private || raw.is_mpim,
            is_archived: raw.is_archived,
            is_member: raw.is_member.unwrap_or(true),
            is_open: raw.is_open,
            is_general: raw.is_general,
            user: None,
            members: raw.members,
            latest: raw.latest,
            last_read: raw.last_read,
        }
    }
}

/// A conversation object from a realtime event (`channel_joined`, `group_joined`).
/// `None` when it lacks an id.
pub(crate) fn conversation_from_event(value: &serde_json::Value) -> Option<Conversation> {
    let is_im = value.get("is_im").and_then(serde_json::Value::as_bool) == Some(true);
    if is_im {
        RawIm::deserialize(value).ok().map(Conversation::from)
    } else {
        RawChannel::deserialize(value).ok().map(Conversation::from)
    }
}

#[derive(Deserialize)]
struct RawIm {
    id: String,
    #[serde(default)]
    user: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    is_archived: bool,
    #[serde(default)]
    is_open: Option<bool>,
    #[serde(default, deserialize_with = "opt_ts")]
    latest: Option<String>,
    #[serde(default, deserialize_with = "opt_ts")]
    last_read: Option<String>,
}

impl From<RawIm> for Conversation {
    fn from(raw: RawIm) -> Self {
        Self {
            id: raw.id,
            name: String::new(),
            kind: ConversationKind::Im,
            is_private: true,
            is_archived: raw.is_archived,
            is_member: true,
            is_open: raw.is_open,
            is_general: None,
            user: raw.user,
            members: Vec::new(),
            latest: raw.latest,
            last_read: raw.last_read,
        }
    }
}
