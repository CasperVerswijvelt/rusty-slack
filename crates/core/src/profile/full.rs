//! The full profile: what is held of it for the run and the view the dialog draws.
//!
//! Contact data and custom fields live here, in memory only. Names, photo, title, status and
//! local time come from the user record, so a live change shows at once. The calls are in
//! `sync/profile_full.rs`.

use super::edit::{self, EditForm, SaveAnswer, SaveState, text};
use crate::details::{Loadable, MemberRow, member_row};
use crate::media::MediaKey;
use crate::model::Model;
use crate::mrkdwn::EmojiRef;
use crate::richtext::link_url;
use chrono::NaiveDate;
use slack_api::{FieldDef, FieldKind, FullProfile, Presence, TeamProfile};
use std::collections::{HashMap, HashSet};
use std::fmt;
use tokio::time::Instant;

const SLACKBOT_ID: &str = "USLACKBOT";

/// Email and phone; `None` when unset or not shown to you.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Contact {
    pub email: Option<String>,
    pub phone: Option<String>,
}

/// One custom field that has a value.
#[derive(Clone, PartialEq, Eq)]
pub struct FieldView {
    pub id: String,
    /// The label of its section; empty without one.
    pub section: String,
    pub label: String,
    pub kind: FieldKind,
    /// The value as shown: a date spelled out, a link's text, people's names.
    pub text: String,
    /// The address a link field opens.
    pub link: Option<String>,
    /// The people of a `user` field.
    pub people: Vec<MemberRow>,
}

/// The open full profile.
#[derive(Clone, PartialEq)]
pub struct FullProfileView {
    pub user_id: String,
    /// Real name, else the shown name, else the id while the user is unknown.
    pub name: String,
    pub title: Option<String>,
    pub pronouns: String,
    /// "March 5, 2021"; empty when not shown.
    pub start_date: String,
    pub avatar: Option<MediaKey>,
    /// As [`crate::ProfileView::status`].
    pub status: Option<(EmojiRef, String, String)>,
    pub status_label: String,
    pub presence: Option<Presence>,
    /// "10:42 local time"; empty while the zone is unknown.
    pub local_time_label: String,
    pub is_self: bool,
    pub is_bot: bool,
    pub deleted: bool,
    /// Message is offered: not yourself, not deactivated.
    pub dm_available: bool,
    /// As [`crate::ProfileView::vip`] and [`crate::ProfileView::vip_can_change`].
    pub vip: bool,
    pub vip_can_change: bool,
    pub contact: Contact,
    /// In the order of the team's sections and fields; empty and hidden ones left out.
    pub fields: Vec<FieldView>,
    /// `Failed` is the line to show with Try again ([`crate::Command::OpenFullProfile`]);
    /// what is known shows all the same.
    pub load: Loadable<()>,
    pub save: SaveState,
    /// Goes up with every save taken: a `Saved` or `Failed` with a higher one than at
    /// Save is the answer to it.
    pub save_seq: u64,
    form: Option<EditForm>,
}

/// A part of "About me": your section's custom fields, and the start date.
#[derive(Clone, PartialEq, Eq)]
pub struct AboutGroup<'a> {
    pub heading: &'a str,
    /// Empty outside the group that shows it.
    pub start_date: &'a str,
    pub fields: Vec<&'a FieldView>,
}

/// The heading of the start date and of the fields without a section.
const ABOUT: &str = "About me";

impl FullProfileView {
    /// The start date and custom fields by section, in the team's order. The start date
    /// leads the "About me" section, or one of its own before the others.
    pub fn about(&self) -> Vec<AboutGroup<'_>> {
        let mut groups: Vec<AboutGroup<'_>> = Vec::new();
        for field in &self.fields {
            let heading = match field.section.as_str() {
                "" => ABOUT,
                label => label,
            };
            match groups.iter_mut().find(|g| g.heading == heading) {
                Some(g) => g.fields.push(field),
                None => groups.push(AboutGroup {
                    heading,
                    start_date: "",
                    fields: vec![field],
                }),
            }
        }
        if !self.start_date.is_empty() {
            match groups.iter_mut().find(|g| g.heading == ABOUT) {
                Some(g) => g.start_date = &self.start_date,
                None => groups.insert(
                    0,
                    AboutGroup {
                        heading: ABOUT,
                        start_date: &self.start_date,
                        fields: Vec::new(),
                    },
                ),
            }
        }
        groups
    }

    /// What the edit dialog starts from; `None` for another person and until your profile is
    /// loaded. Keep it while the dialog is open: later views do not change it.
    pub fn edit_form(&self) -> Option<EditForm> {
        self.form.clone()
    }
}

macro_rules! private {
    ($name:ident, $($shown:ident),*) => {
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($name))
                    $(.field(stringify!($shown), &self.$shown))*
                    .finish_non_exhaustive()
            }
        }
    };
}
private!(Contact,);
private!(FieldView, id, kind);
private!(FullProfileView, user_id, load, save, save_seq);

/// A profile as last read.
pub(crate) struct Known {
    pub profile: FullProfile,
    pub read: Instant,
    /// The person changed since.
    pub stale: bool,
}

pub(crate) struct Open {
    pub user_id: String,
    /// The last call of each kind failed.
    pub profile_failed: bool,
    pub team_failed: bool,
}

/// What is held for the run; sign out drops it.
#[derive(Default)]
pub(crate) struct State {
    pub open: Option<Open>,
    pub known: HashMap<String, Known>,
    /// Loaded once per run.
    pub team: Option<TeamProfile>,
    pub team_loading: bool,
    /// People whose profile is being read.
    pub loading: HashSet<String>,
    /// Changed while being read: read once more.
    pub changed: HashSet<String>,
    /// Of your own profile.
    pub save: SaveState,
    pub save_seq: u64,
    /// The last save that was answered.
    pub saved: Option<SaveAnswer>,
    /// The source's [`crate::PeopleSource::fields_editable`].
    pub fields_editable: bool,
}

impl State {
    /// Ends the save numbered `save_seq` as `next`.
    pub fn answer_save(&mut self, next: SaveState) {
        let failed = match &next {
            SaveState::Failed(words) => Some(words.clone()),
            _ => None,
        };
        let seq = self.save_seq;
        self.saved = Some(SaveAnswer { seq, failed });
        self.save = next;
    }

    pub fn is_open(&self, id: &str) -> bool {
        self.open.as_ref().is_some_and(|o| o.user_id == id)
    }
}

impl Model {
    /// Bots and Slackbot have no profile to read.
    pub(crate) fn is_app(&self, id: &str) -> bool {
        id == SLACKBOT_ID || self.users.get(id).is_some_and(|u| u.is_bot)
    }

    pub(crate) fn full_profile_view(&self, tz: chrono_tz::Tz) -> Option<FullProfileView> {
        let state = &self.full_profile;
        let open = state.open.as_ref()?;
        let id = open.user_id.as_str();
        let user = self.users.get(id);
        let card = super::build(
            id,
            user,
            crate::saved::now_secs(),
            tz,
            self.display.clock,
            |n| self.emoji.resolve(n),
        );
        let known = state.known.get(id).map(|k| &k.profile);
        let or_known = |mine: Option<&String>, theirs: Option<&Option<String>>| {
            mine.filter(|s| !s.is_empty())
                .map(|s| text(s))
                .or_else(|| theirs.and_then(|t| t.as_deref()).map(text))
                .unwrap_or_default()
        };
        let real_name = or_known(user.map(|u| &u.real_name), known.map(|p| &p.real_name));
        let display_name = or_known(
            user.map(|u| &u.display_name),
            known.map(|p| &p.display_name),
        );
        let title = match user.and_then(|u| u.title.as_ref()) {
            Some(t) => Some(text(t)),
            None => known.and_then(|p| p.title.as_deref()).map(text),
        }
        .filter(|t| !t.is_empty());
        let name = [&real_name, &display_name]
            .into_iter()
            .find(|n| !n.is_empty())
            .cloned()
            .unwrap_or(card.name);
        let is_self = self.self_id.as_deref() == Some(id);
        let deleted = user.is_some_and(|u| u.deleted);
        let app = self.is_app(id);
        let waiting = !app
            && ((known.is_none() && state.loading.contains(id))
                || (state.team.is_none() && state.team_loading));
        let load = if open.profile_failed || open.team_failed {
            Loadable::Failed(edit::LOAD_FAILED.into())
        } else if waiting {
            Loadable::Loading
        } else {
            Loadable::Ready(())
        };
        let own = |v: Option<&String>| v.map(|s| text(s)).filter(|s| !s.is_empty());
        let (vip, vip_can_change) = self.vip_marks(id);
        Some(FullProfileView {
            vip,
            vip_can_change,
            user_id: id.into(),
            name,
            title,
            pronouns: own(known.and_then(|p| p.pronouns.as_ref())).unwrap_or_default(),
            start_date: known
                .and_then(|p| p.start_date.as_deref())
                .map(date_text)
                .unwrap_or_default(),
            avatar: card.avatar.or_else(|| {
                known
                    .and_then(|p| p.avatar_url.clone())
                    .map(crate::sync::drop_token)
                    .map(MediaKey)
            }),
            status: card.status,
            status_label: card.status_label,
            presence: self.presence.get(id).copied(),
            local_time_label: card.local_time_label,
            is_self,
            is_bot: app,
            deleted,
            dm_available: !is_self && !deleted,
            contact: Contact {
                email: own(known.and_then(|p| p.email.as_ref())),
                phone: own(known.and_then(|p| p.phone.as_ref())),
            },
            fields: known
                .zip(state.team.as_ref())
                .map(|(p, team)| self.field_views(p, team))
                .unwrap_or_default(),
            load,
            save: if is_self {
                state.save.clone()
            } else {
                SaveState::Idle
            },
            save_seq: state.save_seq,
            form: known.filter(|_| is_self).map(|p| {
                let mut form = EditForm::new(id, p, state.team.as_ref());
                form.allow_custom(state.fields_editable);
                form
            }),
        })
    }

    fn field_views(&self, profile: &FullProfile, team: &TeamProfile) -> Vec<FieldView> {
        let names = self.names();
        ordered(team)
            .into_iter()
            .filter_map(|(section, def)| {
                let field = profile.fields.get(&def.id)?;
                let mut value = text(&field.value);
                let mut link = None;
                let mut people = Vec::new();
                match def.kind {
                    FieldKind::Date => value = date_text(&value),
                    FieldKind::Link => {
                        link = link_url(&value);
                        if !field.alt.is_empty() {
                            value = text(&field.alt);
                        }
                    }
                    FieldKind::User => {
                        people = ids(&value).map(|id| member_row(self, &names, id)).collect();
                        let shown: Vec<&str> = people.iter().map(|p| p.name.as_str()).collect();
                        value = shown.join(", ");
                    }
                    FieldKind::Tags => value = ids(&value).collect::<Vec<_>>().join(", "),
                    _ => {}
                }
                (!value.is_empty()).then(|| FieldView {
                    id: def.id.clone(),
                    section: section.into(),
                    label: def.label.clone(),
                    kind: def.kind,
                    text: value,
                    link,
                    people,
                })
            })
            .collect()
    }
}

/// The entries of a comma separated value.
pub(crate) fn ids(value: &str) -> impl Iterator<Item = &str> {
    value.split(',').map(str::trim).filter(|s| !s.is_empty())
}

/// The fields to show with their section's label, by section then `ordering`.
pub(super) fn ordered(team: &TeamProfile) -> Vec<(&str, &FieldDef)> {
    let section = |id: &str| team.sections.iter().find(|s| s.id == id);
    let mut fields: Vec<_> = team
        .fields
        .iter()
        .filter(|f| !f.is_hidden)
        .filter_map(|f| match section(&f.section_id) {
            Some(s) if s.is_hidden => None,
            Some(s) => Some(((s.order, f.ordering), s.label.as_str(), f)),
            None => Some(((i64::MIN, f.ordering), "", f)),
        })
        .collect();
    fields.sort_by_key(|f| f.0);
    fields.into_iter().map(|f| (f.1, f.2)).collect()
}

/// "March 5, 2021" for `2021-03-05`; anything else as it is.
fn date_text(value: &str) -> String {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map(|d| d.format("%B %-d, %Y").to_string())
        .unwrap_or_else(|_| value.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(start_date: &str, sections: &[&str]) -> FullProfileView {
        let fields = sections
            .iter()
            .map(|s| FieldView {
                id: (*s).into(),
                section: (*s).into(),
                label: String::new(),
                kind: FieldKind::Text,
                text: "x".into(),
                link: None,
                people: Vec::new(),
            })
            .collect();
        FullProfileView {
            user_id: "U1".into(),
            name: String::new(),
            title: None,
            pronouns: String::new(),
            start_date: start_date.into(),
            avatar: None,
            status: None,
            status_label: String::new(),
            presence: None,
            local_time_label: String::new(),
            is_self: false,
            is_bot: false,
            deleted: false,
            dm_available: true,
            vip: false,
            vip_can_change: false,
            contact: Contact::default(),
            fields,
            load: Loadable::Ready(()),
            save: SaveState::Idle,
            save_seq: 0,
            form: None,
        }
    }

    fn shown(v: &FullProfileView) -> Vec<(&str, &str, usize)> {
        v.about()
            .iter()
            .map(|g| (g.heading, g.start_date, g.fields.len()))
            .collect()
    }

    #[test]
    fn about_groups_by_section_and_places_the_start_date() {
        let v = view("May 1", &["Work", "Work", ""]);
        assert_eq!(shown(&v), [("Work", "", 2), ("About me", "May 1", 1)]);
        let v = view("May 1", &["Work"]);
        assert_eq!(shown(&v), [("About me", "May 1", 0), ("Work", "", 1)]);
        assert!(view("", &[]).about().is_empty());
    }
}
