//! `@` rows: people, user groups, `@here`, `@channel`, `@everyone`.

use super::{AcData, AcIcon, AcKind, AcRow, Entry, Insertion, score};
use crate::display::NameForm;
use crate::media::MediaKey;
use slack_store::UserRecord;

/// A user the list can offer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcPerson {
    pub id: String,
    /// The shown name: display name, else real name, else handle.
    pub name: String,
    /// What the inserted pill says: the name picked in Preferences, as the sent message will.
    pub pill_name: String,
    pub real_name: String,
    pub handle: String,
    pub avatar: Option<MediaKey>,
    /// In the open conversation (see [`AcData::members_known`]).
    pub member: bool,
}

impl AcPerson {
    pub(crate) fn from_record(u: &UserRecord, member: bool, form: NameForm) -> Self {
        AcPerson {
            id: u.id.clone(),
            // Suggestions are listed and matched by display name, whatever is picked.
            name: NameForm::Display.of(u).to_string(),
            pill_name: form.of(u).to_string(),
            real_name: u.real_name.clone(),
            handle: u.name.clone(),
            avatar: u.avatar_url.clone().map(MediaKey),
            member,
        }
    }

    fn matches(&self, q: &str) -> Option<u8> {
        score(q, &[&self.name, &self.real_name, &self.handle], false)
    }
}

/// A user group (`@handle`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AcGroup {
    pub id: String,
    /// Without the `@`.
    pub handle: String,
    pub name: String,
}

const BROADCASTS: [(&str, &[&str], &str); 3] = [
    (
        "here",
        &["here"],
        "Notify everyone in this channel who is online",
    ),
    (
        "channel",
        &["channel", "group"],
        "Notify everyone in this channel",
    ),
    (
        "everyone",
        &["everyone"],
        "Notify everyone in the workspace",
    ),
];

fn person_entry(p: &AcPerson, data: &AcData) -> Entry {
    let mut row = AcRow::new(
        format!("user:{}", p.id),
        AcKind::Person,
        p.name.clone(),
        AcIcon::Avatar {
            avatar: p.avatar.clone(),
            tile: crate::view::initial(&p.name),
            presence: data.presence.get(&p.id).copied(),
        },
    );
    row.status = data.statuses.get(&p.id).cloned();
    row.secondary = Some(p.real_name.clone()).filter(|r| !r.is_empty() && *r != p.name);
    if data.members_known && !p.member {
        row.context = Some("Not in channel".into());
    }
    Entry {
        row,
        insertion: Insertion::Pill {
            id: format!("user:{}", p.id),
            label: format!("@{}", p.pill_name),
            trailing_space: true,
        },
    }
}

/// Conversation members, user groups, broadcasts, then the other people, then the search's
/// people the core did not know; each by match, then name.
pub(super) fn entries(
    query: &str,
    data: &AcData,
    remote: &[AcPerson],
    remote_exact: bool,
) -> Vec<Entry> {
    let q = query.to_lowercase();
    let mut members: Vec<(u8, String, Entry)> = Vec::new();
    let mut others: Vec<(u8, String, Entry)> = Vec::new();
    for p in data.people.iter() {
        let Some(s) = p.matches(&q) else { continue };
        let bucket = if !data.members_known || p.member {
            &mut members
        } else {
            &mut others
        };
        bucket.push((s, p.name.to_lowercase(), person_entry(p, data)));
    }
    let mut groups: Vec<(u8, String, Entry)> = data
        .groups
        .iter()
        .filter_map(|g| {
            let s = score(&q, &[&g.handle, &g.name], false)?;
            let primary = if g.name.is_empty() {
                &g.handle
            } else {
                &g.name
            };
            let mut row = AcRow::new(
                format!("group:{}", g.id),
                AcKind::Group,
                primary.clone(),
                AcIcon::Group,
            );
            row.secondary = Some(format!("@{}", g.handle));
            Some((
                s,
                primary.to_lowercase(),
                Entry {
                    row,
                    insertion: Insertion::Pill {
                        id: format!("group:{}", g.id),
                        label: format!("@{}", g.handle),
                        trailing_space: true,
                    },
                },
            ))
        })
        .collect();
    for bucket in [&mut members, &mut others, &mut groups] {
        bucket.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    }
    let broadcasts = BROADCASTS
        .iter()
        .filter(|(word, _, _)| *word != "everyone" || data.in_general)
        .filter(|(_, names, _)| score(&q, names, false).is_some())
        .map(|(word, _, description)| {
            let mut row = AcRow::new(
                format!("broadcast:{word}"),
                AcKind::Broadcast,
                format!("@{word}"),
                AcIcon::Broadcast,
            );
            row.secondary = Some((*description).into());
            Entry {
                row,
                insertion: Insertion::Pill {
                    id: format!("broadcast:{word}"),
                    label: format!("@{word}"),
                    trailing_space: true,
                },
            }
        });
    let mut out: Vec<Entry> = members.into_iter().map(|e| e.2).collect();
    out.extend(groups.into_iter().map(|e| e.2));
    out.extend(broadcasts);
    out.extend(others.into_iter().map(|e| e.2));
    // The search's people, in the server's order: all of them for the query they answer,
    // else those the new query still matches.
    for p in remote {
        let key = format!("user:{}", p.id);
        if out.iter().any(|e| e.row.key == key) || !(remote_exact || p.matches(&q).is_some()) {
            continue;
        }
        out.push(person_entry(p, data));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_names_change_the_pill_only_and_the_mention_keeps_the_id() {
        let u = UserRecord {
            id: "U1".into(),
            name: "al".into(),
            display_name: "ada".into(),
            real_name: "Ada Lovelace".into(),
            ..Default::default()
        };
        let offered = |form, query| {
            let data = AcData {
                people: std::sync::Arc::new(vec![AcPerson::from_record(&u, false, form).into()]),
                ..AcData::default()
            };
            let found = entries(query, &data, &[], false);
            found
                .into_iter()
                .filter(|e| e.row.key == "user:U1")
                .map(|e| (e.row, e.insertion))
                .next()
        };
        // By display name, full name and handle.
        for query in ["ada", "lovel", "al"] {
            let (today, _) = offered(NameForm::Display, query).unwrap();
            let (row, insertion) = offered(NameForm::Full, query).unwrap();
            assert_eq!(row, today, "{query}");
            let pill = Insertion::Pill {
                id: "user:U1".into(),
                label: "@Ada Lovelace".into(),
                trailing_space: true,
            };
            assert_eq!(insertion, pill);
        }
    }
}
