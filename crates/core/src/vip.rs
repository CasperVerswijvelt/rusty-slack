//! VIPs: the people whose messages also come through a pause. Slack keeps the list in the
//! `vip_users` user pref (a csv); the switch beside it is kept on this computer.

use crate::media::MediaKey;
use crate::model::Model;
use slack_store::UserRecord;

pub(crate) const VIP_PREF: &str = "vip_users";
/// The switch "Always allow notifications from VIPs" in this workspace's cache.
pub(crate) const ALWAYS_NOTIFY_PREF: &str = "vip_always_notify";

/// Whether the list can be changed on real accounts. Off until Slack's write of `vip_users`
/// was checked. The demo ignores it. Ask [`vip_writable`].
pub const VIP_WRITES_AVAILABLE: bool = false;

/// The most people Slack keeps as VIPs.
pub const VIP_MAX: usize = 300;

pub fn vip_writable(demo: bool) -> bool {
    demo || VIP_WRITES_AVAILABLE
}

/// The ids of a csv, in its order: spaces, empty entries and doubles left out.
pub(crate) fn parse(csv: &str) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for id in csv.split(',').map(str::trim) {
        if !id.is_empty() {
            put(&mut ids, id, true);
        }
    }
    ids
}

/// Adds `user` at the end of the list, or takes them out.
pub(crate) fn put(list: &mut Vec<String>, user: &str, vip: bool) {
    if !vip {
        list.retain(|id| id != user);
    } else if !list.iter().any(|id| id == user) {
        list.push(user.into());
    }
}

/// What the model holds of the VIPs.
#[derive(Debug, Default)]
pub(crate) struct Vips {
    /// The list as shown.
    pub users: Vec<String>,
    /// The switch was turned off: a pause holds VIPs like anyone.
    pub always_notify_off: bool,
    pub writable: bool,
    /// The people the last [`crate::VipCommand::Search`] found, best first.
    pub matches: Vec<UserRecord>,
    pub matches_for: String,
    /// The sidebar's "VIP unreads".
    pub section: crate::vip_section::VipSection,
}

impl Vips {
    pub fn has(&self, user: &str) -> bool {
        self.users.iter().any(|id| id == user)
    }

    /// Whether a message of `user` comes through a pause.
    pub fn breaks_through(&self, user: Option<&str>) -> bool {
        !self.always_notify_off && user.is_some_and(|u| self.has(u))
    }
}

/// One person of the VIP list, or one the add field offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VipRow {
    pub id: String,
    /// The id while the user is not known yet.
    pub name: String,
    pub avatar: Option<MediaKey>,
}

/// Preferences > VIP.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VipView {
    /// In the order added.
    pub rows: Vec<VipRow>,
    /// The list can be changed here: add and remove are offered.
    pub writable: bool,
    /// [`VIP_MAX`] is reached.
    pub full: bool,
    /// "Always allow notifications from VIPs".
    pub always_notify: bool,
    /// For the last [`crate::VipCommand::Search`]: neither yourself nor a VIP.
    pub matches: Vec<VipRow>,
    /// The query `matches` answers: until it is the one typed, "no match" is not known.
    pub matches_for: String,
}

impl Model {
    pub(crate) fn vip_view(&self) -> VipView {
        let row = |id: &str, user: Option<&UserRecord>| VipRow {
            id: id.into(),
            name: user.map_or(id, |u| self.display.names.of(u)).into(),
            avatar: user.and_then(|u| u.avatar_url.clone()).map(MediaKey),
        };
        let vips = &self.vip;
        VipView {
            rows: vips
                .users
                .iter()
                .map(|id| row(id, self.users.get(id)))
                .collect(),
            writable: vips.writable,
            full: vips.users.len() >= VIP_MAX,
            always_notify: !vips.always_notify_off,
            matches_for: vips.matches_for.clone(),
            matches: (vips.matches.iter())
                .filter(|u| !vips.has(&u.id))
                .map(|u| row(&u.id, Some(u)))
                .collect(),
        }
    }

    /// Whether `user` is a VIP, and whether a control to change that is offered.
    pub(crate) fn vip_marks(&self, user: &str) -> (bool, bool) {
        let can = self.vip.writable && self.self_id.as_deref() != Some(user);
        (self.vip.has(user), can)
    }
}
