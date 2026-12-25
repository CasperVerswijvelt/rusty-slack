//! What you may do in a conversation: Slack's `permissions.info` answer once per open, and
//! the local rules from the reference. Remove from channel follows D5.

use super::Facts;
use crate::channel_admin::{ChannelSwitches, SettingRight};

/// The `permissions.info` names asked for.
pub(crate) const PERMISSIONS: [&str; 4] = [
    "RENAME_CHANNEL",
    "ARCHIVE_CHANNEL",
    "UNARCHIVE_CHANNEL",
    "MANAGE_CHANNEL_POSTING_PERMISSIONS",
];

/// Slack's answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Slack {
    pub rename: bool,
    pub archive: bool,
    pub unarchive: bool,
    pub posting: bool,
}

impl Slack {
    pub fn from_allowed(allowed: &[String]) -> Self {
        let has = |name: &str| allowed.iter().any(|a| a == name);
        Slack {
            rename: has(PERMISSIONS[0]),
            archive: has(PERMISSIONS[1]),
            unarchive: has(PERMISSIONS[2]),
            posting: has(PERMISSIONS[3]),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Rights {
    pub rename: bool,
    pub archive: bool,
    pub unarchive: bool,
    pub leave: bool,
    pub edit_topic: bool,
    /// "Add people" is offered.
    pub invite: bool,
    /// Turning the channel into a private one.
    pub make_private: SettingRight,
    /// Changing who may post.
    pub posting: SettingRight,
}

/// The rights in a channel (a DM has none). Without Slack's answer the creator and a
/// workspace admin may rename, archive and unarchive, an admin set who posts. Never archive #general or a channel the
/// organisation requires, nor an archived one, which can only be
/// unarchived; a non-member acts only as an admin. `switches`: what this app can change.
pub(crate) fn rights(f: &Facts, me: &str, admin: bool, switches: ChannelSwitches) -> Rights {
    let member = f.member == Some(true);
    let present = member || admin;
    let live = !f.archived;
    let slack = f.slack.unwrap_or_else(|| {
        let own = admin || f.creator.as_deref() == Some(me);
        Slack {
            rename: own,
            archive: own,
            unarchive: own,
            posting: admin,
        }
    });
    Rights {
        rename: live && present && slack.rename,
        archive: live && present && slack.archive && !f.general && !f.org_mandatory,
        unarchive: f.archived && slack.unarchive,
        leave: live && member && !f.general && !f.org_mandatory,
        edit_topic: live && present,
        invite: live && present,
        make_private: SettingRight::of(
            live && !f.private && !f.general && admin,
            switches.make_private,
        ),
        posting: SettingRight::of(live && present && slack.posting, switches.posting),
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

#[cfg(test)]
mod tests {
    use super::*;

    const ON: ChannelSwitches = ChannelSwitches {
        bookmark_order: true,
        make_private: true,
        posting: true,
    };

    fn facts(creator: &str, member: bool) -> Facts {
        Facts {
            creator: Some(creator.into()),
            member: Some(member),
            ..Default::default()
        }
    }

    #[test]
    fn an_archived_channel_can_only_be_unarchived() {
        let archived = |creator| Facts {
            archived: true,
            ..facts(creator, true)
        };
        // Until Slack answers: the creator or an admin.
        for (creator, admin, may) in [
            ("me", false, true),
            ("ann", true, true),
            ("ann", false, false),
        ] {
            let got = rights(&archived(creator), "me", admin, ON);
            let want = Rights {
                unarchive: may,
                ..Default::default()
            };
            assert_eq!(got, want, "{creator} {admin}");
        }
        // Then its answer, whoever you are.
        for may in [true, false] {
            let f = Facts {
                slack: Some(Slack {
                    rename: true,
                    archive: true,
                    unarchive: may,
                    posting: true,
                }),
                ..archived(if may { "ann" } else { "me" })
            };
            assert_eq!(rights(&f, "me", !may, ON).unarchive, may);
        }
        assert!(!rights(&facts("me", true), "me", true, ON).unarchive);
    }

    #[test]
    fn who_may_make_a_channel_private_and_set_who_posts() {
        use SettingRight::{No, Off, Yes};
        let got = |f: &Facts, admin, switches| {
            let r = rights(f, "me", admin, switches);
            (r.make_private, r.posting)
        };
        let plain = facts("me", true);
        assert_eq!(got(&plain, true, ON), (Yes, Yes));
        // The app has no call for them: drawn, not to be used.
        assert_eq!(got(&plain, true, ChannelSwitches::default()), (Off, Off));
        assert_eq!(got(&plain, false, ON), (No, No));
        let with = |edit: fn(&mut Facts)| {
            let mut f = facts("me", true);
            edit(&mut f);
            f
        };
        assert_eq!(got(&with(|f| f.private = true), true, ON), (No, Yes));
        assert_eq!(got(&with(|f| f.general = true), true, ON), (No, Yes));
        assert_eq!(got(&with(|f| f.archived = true), true, ON), (No, No));
        let slack = |posting| Slack {
            rename: false,
            archive: false,
            unarchive: false,
            posting,
        };
        let mut f = facts("ann", true);
        f.slack = Some(slack(true));
        assert_eq!(got(&f, false, ON), (No, Yes));
        f.slack = Some(slack(false));
        assert_eq!(got(&f, true, ON), (Yes, No));
        // Not in it, and no admin.
        f = facts("ann", false);
        f.slack = Some(slack(true));
        assert_eq!(got(&f, false, ON), (No, No));
    }
}
