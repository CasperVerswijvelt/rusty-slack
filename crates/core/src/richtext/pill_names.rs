//! The words a mention pill shows in the composer: `@Display Name`, `#channel-name`.

use super::Inline;
use crate::display::NameForm;
use crate::model::Users;
use slack_store::ConversationRecord;
use std::collections::{HashMap, HashSet};

/// Names of users and channels by id, as the view last knew them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PillNames {
    users: HashMap<String, String>,
    channels: HashMap<String, String>,
    /// Group handles by id.
    groups: HashMap<String, String>,
    /// Bots and deactivated accounts.
    not_people: HashSet<String>,
}

impl PillNames {
    pub(crate) fn build(users: &Users, convs: &[ConversationRecord], form: NameForm) -> Self {
        Self {
            users: users
                .values()
                .map(|u| (u.id.clone(), form.of(u).to_string()))
                .filter(|(_, n)| !n.is_empty())
                .collect(),
            channels: convs
                .iter()
                .filter(|c| !c.name.is_empty())
                .map(|c| (c.id.clone(), c.name.clone()))
                .collect(),
            groups: HashMap::new(),
            not_people: users
                .values()
                .filter(|u| u.is_bot || u.deleted || u.id == "USLACKBOT")
                .map(|u| u.id.clone())
                .collect(),
        }
    }

    /// Adds the user groups' handles.
    pub(crate) fn with_groups(mut self, groups: &[slack_api::UserGroup]) -> Self {
        self.groups = groups
            .iter()
            .filter(|g| !g.handle.is_empty())
            .map(|g| (g.id.clone(), g.handle.clone()))
            .collect();
        self
    }

    /// The name of user `id` by the picked form, when known. For chips, read as they draw.
    pub fn user(&self, id: &str) -> Option<&str> {
        self.users.get(id).map(String::as_str)
    }

    /// The name of `id` when it is known to be a person who can be invited.
    pub(crate) fn person(&self, id: &str) -> Option<&str> {
        self.user(id).filter(|_| !self.not_people.contains(id))
    }

    /// The name of channel `id`, when known. None for direct messages.
    pub(crate) fn channel(&self, id: &str) -> Option<&str> {
        let name = self.channels.get(id).filter(|_| !id.starts_with('D'))?;
        // A group message's made-up name.
        (!name.starts_with("mpdm-")).then_some(name)
    }

    /// The pill text of a user, channel or user group mention: the name when known, else the
    /// id. A group shows its `@handle`. Any other inline gives `None`.
    pub fn label(&self, inline: &Inline) -> Option<String> {
        Some(match inline {
            Inline::User(id, _) => format!("@{}", self.users.get(id).unwrap_or(id)),
            Inline::Channel(id, _) => format!("#{}", self.channels.get(id).unwrap_or(id)),
            Inline::Group(id, _) => format!("@{}", self.groups.get(id).unwrap_or(id)),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slack_store::{ConversationKind, UserRecord};

    #[test]
    fn pill_label_uses_display_name_and_channel_name() {
        let mut users = Users::default();
        let user = |id: &str, name: &str, real: &str, display: &str| UserRecord {
            id: id.into(),
            name: name.into(),
            real_name: real.into(),
            display_name: display.into(),
            ..UserRecord::default()
        };
        users.insert("U1".into(), user("U1", "ann", "Ann Real", "Annie"));
        users.insert("U2".into(), user("U2", "bob", "Bob Real", ""));
        let conv = ConversationRecord {
            id: "C1".into(),
            name: "general".into(),
            kind: ConversationKind::Channel,
            is_private: false,
            unread: false,
            mentions: 0,
            latest_ts: None,
            dm_peer: None,
            mpim_members: vec![],
            last_read: None,
        };
        let names = PillNames::build(&users, &[conv], NameForm::Display);
        let label = |i: Inline| names.label(&i).unwrap();
        assert_eq!(
            label(Inline::User("U1".into(), Default::default())),
            "@Annie"
        );
        assert_eq!(
            label(Inline::User("U2".into(), Default::default())),
            "@Bob Real"
        );
        assert_eq!(label(Inline::User("U9".into(), Default::default())), "@U9");
        assert_eq!(
            label(Inline::Channel("C1".into(), Default::default())),
            "#general"
        );
        assert_eq!(
            label(Inline::Channel("C9".into(), Default::default())),
            "#C9"
        );
        assert_eq!(label(Inline::Group("S1".into(), Default::default())), "@S1");
    }
}
