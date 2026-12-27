//! The words a pill shows in the composer: `@Display Name`, `#channel-name`, a date.

use super::Inline;
use crate::display::{HourClock, NameForm};
use crate::model::Users;
use crate::said::{UNKNOWN_CHANNEL, UNKNOWN_USER};
use chrono_tz::Tz;
use slack_store::{ConversationRecord, UserRecord};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Names of users and channels by id, and how a date is written, as the view last knew them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PillNames {
    /// Shared strings: a changed name copies the map, as views hold the last one.
    users: HashMap<Arc<str>, Arc<str>>,
    channels: HashMap<String, String>,
    /// Group handles by id.
    groups: HashMap<String, String>,
    /// Bots and deactivated accounts.
    not_people: HashSet<String>,
    /// Your zone and clock; `None` before the first view.
    time: Option<(Tz, HourClock)>,
}

impl PillNames {
    pub(crate) fn build(users: &Users, convs: &[ConversationRecord], form: NameForm) -> Self {
        let mut names = Arc::new(Self {
            users: HashMap::new(),
            channels: convs
                .iter()
                .filter(|c| !c.name.is_empty())
                .map(|c| (c.id.clone(), c.name.clone()))
                .collect(),
            groups: HashMap::new(),
            not_people: HashSet::new(),
            time: None,
        });
        Self::update(&mut names, users.values(), form);
        Arc::unwrap_or_clone(names)
    }

    /// Sets what is said of `users`, which changed; `names` stays as it is when it says that.
    pub(crate) fn update<'a>(
        names: &mut Arc<Self>,
        users: impl Iterator<Item = &'a UserRecord>,
        form: NameForm,
    ) {
        for u in users {
            let name = Some(form.of(u)).filter(|n| !n.is_empty());
            if names.user(&u.id) != name {
                let users = &mut Arc::make_mut(names).users;
                match name {
                    Some(n) => users.insert(u.id.as_str().into(), n.into()),
                    None => users.remove(u.id.as_str()),
                };
            }
            let no_person = u.is_bot || u.deleted || u.id == "USLACKBOT";
            if names.not_people.contains(&u.id) != no_person {
                let not_people = &mut Arc::make_mut(names).not_people;
                match no_person {
                    true => not_people.insert(u.id.clone()),
                    false => not_people.remove(&u.id),
                };
            }
        }
    }

    /// Sets your zone and clock; `names` stays as it is when it has them.
    pub(crate) fn set_time(names: &mut Arc<Self>, tz: Tz, clock: HourClock) {
        if names.time != Some((tz, clock)) {
            Arc::make_mut(names).time = Some((tz, clock));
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
        self.users.get(id).map(|n| &**n)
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

    /// The pill text of a user, channel or user group mention: the name when known, else
    /// that it is not. A group shows its `@handle`. A date element says what messages say of
    /// it. Any other inline gives `None`.
    pub fn label(&self, inline: &Inline) -> Option<String> {
        Some(match inline {
            Inline::User(id, _) => format!("@{}", self.user(id).unwrap_or(UNKNOWN_USER)),
            Inline::Channel(id, _) => {
                format!("#{}", self.channels.get(id).map_or(UNKNOWN_CHANNEL, |n| n))
            }
            Inline::Group(id, _) => format!("@{}", self.groups.get(id).map_or("group", |n| n)),
            Inline::Other(v) => {
                let (tz, clock) = self.time.unwrap_or((Tz::UTC, HourClock::default()));
                let now = crate::saved::now_secs();
                return crate::date_token::element_words(v, tz, now, clock);
            }
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use slack_store::ConversationKind;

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
        assert_eq!(
            label(Inline::User("U9".into(), Default::default())),
            "@Unknown user"
        );
        assert_eq!(
            label(Inline::Channel("C1".into(), Default::default())),
            "#general"
        );
        assert_eq!(
            label(Inline::Channel("C9".into(), Default::default())),
            "#unknown channel"
        );
        assert_eq!(
            label(Inline::Group("S1".into(), Default::default())),
            "@group"
        );
    }

    #[test]
    fn a_date_is_labelled_as_messages_show_it() {
        let mut names = Arc::new(PillNames::default());
        PillNames::set_time(&mut names, chrono_tz::Europe::Brussels, HourClock::Twelve);
        let label = |v: serde_json::Value| names.label(&Inline::Other(v));
        let date = |format: &str| {
            json!({"type": "date", "timestamp": 1_392_701_985, "format": format,
                   "fallback": "back\nup"})
        };
        let at = label(date("{date_num} at {time}"));
        assert_eq!(at.as_deref(), Some("2014-02-18 at 6:39 AM"));
        for format in ["", "{moon}"] {
            assert_eq!(label(date(format)).as_deref(), Some("back up"), "{format}");
        }
        assert_eq!(label(json!({"type": "date"})), None);
        assert_eq!(label(json!({"type": "widget", "fallback": "x"})), None);
    }
}
