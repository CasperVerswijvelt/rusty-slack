//! The demo's full profiles: invented contact data and custom fields for everyone, and your
//! own edits. They live in memory; a name or title also changes the demo store.

use super::*;
use slack_api::{
    FieldDef, FieldKind, FieldValue, FullProfile, ProfileChange, ProfileSection, TeamProfile,
};

/// What you changed, by user id.
#[derive(Default)]
pub(crate) struct DemoPeople {
    edited: Mutex<HashMap<String, FullProfile>>,
}

const DEPARTMENT: &str = "XfDEMODEPT";
const STARTED: &str = "XfDEMOSTART";
const MANAGER: &str = "XfDEMOMANAGER";
const WEBSITE: &str = "XfDEMOSITE";
const ABOUT: &str = "XfDEMOABOUT";
const DEPARTMENTS: [&str; 4] = ["Engineering", "Design", "Product", "Operations"];
const TITLES: [&str; 6] = [
    "Software Engineer",
    "Product Designer",
    "Product Manager",
    "Site Reliability Engineer",
    "Data Analyst",
    "Support Lead",
];

pub(super) fn team_profile() -> TeamProfile {
    let section = |id: &str, label: &str, order| ProfileSection {
        id: id.into(),
        label: label.into(),
        order,
        is_hidden: false,
        section_type: "custom".into(),
    };
    let field = |id: &str, ordering, label: &str, kind, section: &str| FieldDef {
        id: id.into(),
        ordering,
        label: label.into(),
        kind,
        section_id: section.into(),
        ..FieldDef::default()
    };
    TeamProfile {
        sections: vec![
            section("SecDEMOWORK", "Work", 1),
            section("SecDEMOABOUT", "About me", 2),
        ],
        fields: vec![
            FieldDef {
                possible_values: DEPARTMENTS.map(String::from).into(),
                ..field(
                    DEPARTMENT,
                    0,
                    "Department",
                    FieldKind::OptionsList,
                    "SecDEMOWORK",
                )
            },
            field(STARTED, 1, "Start date", FieldKind::Date, "SecDEMOWORK"),
            field(MANAGER, 2, "Manager", FieldKind::User, "SecDEMOWORK"),
            field(WEBSITE, 0, "Website", FieldKind::Link, "SecDEMOABOUT"),
            field(ABOUT, 1, "About me", FieldKind::LongText, "SecDEMOABOUT"),
        ],
    }
}

/// A number of its own for each demo person, below 100: the two workspaces and the people
/// only the search knows have their own ranges.
fn number(id: &str) -> usize {
    let digits = id.trim_start_matches(|c: char| !c.is_ascii_digit());
    let base = match &id[..id.len() - digits.len()] {
        "UDEMOE" => 40,
        "UNWL" => 60,
        _ => 0,
    };
    base + digits.parse::<usize>().unwrap_or(0)
}

impl DemoSource {
    /// The cached record of `id`, else the one the people search gives.
    pub(super) fn person(&self, id: &str) -> slack_api::Result<slack_api::User> {
        let cached = self.read(|s| s.users(&[id.to_string()]))?.pop();
        cached
            .map(super::slack::api_user)
            .or_else(|| self.edge_search("").into_iter().find(|u| u.id == id))
            .ok_or_else(|| slack_api::Error::Slack {
                code: "user_not_found".into(),
            })
    }

    pub(super) fn full_profile(&self, id: &str) -> slack_api::Result<FullProfile> {
        let user = self.person(id)?;
        let edited = self.people.edited.lock().unwrap().get(id).cloned();
        let profile = edited.unwrap_or_else(|| self.invented(&user));
        // The status and the photo are the user record's.
        Ok(FullProfile {
            status_text: user.status_text.filter(|s| !s.is_empty()),
            status_emoji: user.status_emoji.filter(|s| !s.is_empty()),
            status_expiration: user.status_expiration,
            avatar_url: user.image_192.or(user.avatar_url),
            ..profile
        })
    }

    fn invented(&self, user: &slack_api::User) -> FullProfile {
        let n = number(&user.id);
        // You manage everyone; the second person manages you.
        let manager = self.p.users[usize::from(user.id == self.p.self_id())].0;
        let value = |id: &str, value: String, alt: &str| {
            let alt = alt.to_string();
            (id.to_string(), FieldValue { value, alt })
        };
        let started = format!("{}-{:02}-{:02}", 2018 + n % 7, 1 + n % 12, 1 + n % 28);
        FullProfile {
            real_name: user.real_name.clone(),
            display_name: user.display_name.clone(),
            title: user
                .title
                .clone()
                .or_else(|| Some(TITLES[n % TITLES.len()].into())),
            phone: Some(format!("+1 555 01{:02}", n % 100)),
            email: Some(format!("{}@example.com", user.name)),
            pronouns: ["she/her", "he/him", "they/them"]
                .get(n % 5)
                .map(|p| p.to_string()),
            fields: [
                value(DEPARTMENT, DEPARTMENTS[n % DEPARTMENTS.len()].into(), ""),
                value(STARTED, started, ""),
                value(MANAGER, manager.into(), ""),
                value(
                    WEBSITE,
                    format!("https://example.com/people/{}", user.name),
                    "Personal page",
                ),
                value(
                    ABOUT,
                    "Happiest with a clear problem and a fresh coffee. Ask me about the \
                     release checklist, or where the good lunch places are."
                        .into(),
                    "",
                ),
            ]
            .into(),
            ..FullProfile::default()
        }
    }

    /// Applies `change` to your own profile and answers all of it.
    pub(super) fn change_profile(&self, change: &ProfileChange) -> slack_api::Result<FullProfile> {
        let me = self.p.self_id();
        let mut p = self.full_profile(me)?;
        let set = |to: &mut Option<String>, from: &Option<String>| {
            if let Some(v) = from {
                *to = Some(v.clone()).filter(|v| !v.is_empty());
            }
        };
        // Slack reserves the name of its own bot.
        let reserved = |name: &Option<String>| {
            name.as_deref()
                .is_some_and(|n| n.eq_ignore_ascii_case("slackbot"))
        };
        if reserved(&change.real_name) || reserved(&change.display_name) {
            return Err(slack_api::Error::Slack {
                code: "reserved_name".into(),
            });
        }
        set(&mut p.real_name, &change.real_name);
        set(&mut p.display_name, &change.display_name);
        set(&mut p.title, &change.title);
        set(&mut p.phone, &change.phone);
        for (id, field) in &change.fields {
            if field.value.is_empty() {
                p.fields.remove(id);
            } else {
                p.fields.insert(id.clone(), field.clone());
            }
        }
        self.write(|s| {
            let Some(mut record) = s.users(&[me.to_string()])?.pop() else {
                return Ok(());
            };
            record.real_name = p.real_name.clone().unwrap_or_default();
            record.display_name = p.display_name.clone().unwrap_or_default();
            record.title = p.title.clone();
            s.put_users(&[record])
        })?;
        self.people
            .edited
            .lock()
            .unwrap()
            .insert(me.into(), p.clone());
        Ok(p)
    }
}
