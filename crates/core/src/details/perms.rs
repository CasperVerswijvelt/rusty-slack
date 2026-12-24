//! What you may do in a conversation: Slack's `permissions.info` answer once per open, and
//! the local rules from the reference. Remove from channel follows D5.

use super::Facts;

/// The `permissions.info` names asked for.
pub(crate) const PERMISSIONS: [&str; 2] = ["RENAME_CHANNEL", "ARCHIVE_CHANNEL"];

/// Slack's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Slack {
    pub rename: bool,
    pub archive: bool,
}

impl Slack {
    pub fn from_allowed(allowed: &[String]) -> Self {
        let has = |name: &str| allowed.iter().any(|a| a == name);
        Slack {
            rename: has(PERMISSIONS[0]),
            archive: has(PERMISSIONS[1]),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Rights {
    pub rename: bool,
    pub archive: bool,
    pub leave: bool,
    pub edit_topic: bool,
    /// "Add people" is offered.
    pub invite: bool,
}

/// The rights in a channel (a DM has none). Without Slack's answer the creator and a
/// workspace admin may rename and archive. Never archive #general or a channel the
/// organisation requires, nor an archived one; a non-member acts only as an admin.
pub(crate) fn rights(f: &Facts, me: &str, admin: bool, slack: Option<Slack>) -> Rights {
    let member = f.member == Some(true);
    let present = member || admin;
    let live = !f.archived;
    let slack = slack.unwrap_or_else(|| {
        let own = admin || f.creator.as_deref() == Some(me);
        Slack {
            rename: own,
            archive: own,
        }
    });
    Rights {
        rename: live && present && slack.rename,
        archive: live && present && slack.archive && !f.general && !f.org_mandatory,
        leave: member && !f.general && !f.org_mandatory,
        edit_topic: live && present,
        invite: live && present,
    }
}

/// D5: "Remove from channel" is offered to workspace admins and owners, the channel creator,
/// and in private channels to every member; never for yourself, in #general or when archived.
pub(crate) fn can_remove(f: &Facts, private: bool, me: &str, admin: bool, user: &str) -> bool {
    user != me
        && !f.archived
        && !f.general
        && (admin || (f.member == Some(true) && (private || f.creator.as_deref() == Some(me))))
}
