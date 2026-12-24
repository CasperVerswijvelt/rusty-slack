//! Editing your own profile: the form, its checks, what is sent and how the answer reads.

use super::full::ordered;
use crate::richtext::link_url;
use chrono::NaiveDate;
use slack_api::{Error, FieldKind, FieldValue, FullProfile, ProfileChange, TeamProfile};
use std::fmt;

/// Whether custom fields can be edited on a real account: Slack's docs do not say that a
/// partial `fields` map leaves the others alone.
pub const PROFILE_FIELDS_AVAILABLE: bool = false;

/// Whether this run may edit custom fields: the demo, and a real account once
/// [`PROFILE_FIELDS_AVAILABLE`] is on.
pub fn profile_fields_available(demo: bool) -> bool {
    demo || PROFILE_FIELDS_AVAILABLE
}

/// `users.profile.set`'s documented limits, in characters.
const NAME_MAX: usize = 50;
const DISPLAY_NAME_MAX: usize = 80;
const TEXT_MAX: usize = 256;
const LONG_TEXT_MAX: usize = 5000;

pub(crate) const LOAD_FAILED: &str = "Couldn't load the profile. Try again.";
pub(crate) const NOT_TAKEN: &str = "Slack did not take the change.";
/// The answer was lost and the profile could not be read again.
pub(crate) const UNSURE: &str = "Couldn't tell if the profile was saved. Try again.";
const IN_SLACK: &str = "You can change this in Slack.";
const MANAGED: &str = "Your company manages this.";

/// Where saving your profile stands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum SaveState {
    #[default]
    Idle,
    Saving,
    /// The words to show; the form keeps what was typed.
    Failed(String),
    Saved,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldId {
    FullName,
    DisplayName,
    Title,
    Phone,
    /// A custom field by its id.
    Custom(String),
}

/// What a field is edited with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    Text,
    LongText,
    Link,
    /// Typed as `YYYY-MM-DD`.
    Date,
    /// A menu of [`EditField::options`].
    Options,
}

#[derive(Clone, PartialEq, Eq)]
pub struct EditField {
    pub id: FieldId,
    pub label: String,
    /// The team's help line for a custom field; may be empty.
    pub hint: String,
    pub kind: InputKind,
    /// What the input holds; write it with [`EditForm::set`].
    pub value: String,
    /// Most characters; `None` without a documented limit.
    pub limit: Option<usize>,
    pub options: Vec<String>,
    pub enabled: bool,
    /// Why it is not.
    pub reason: Option<&'static str>,
    initial: String,
    /// The text of a link, kept as it was.
    alt: String,
    /// A custom field this run may not send, whatever `enabled` says.
    locked: bool,
}

/// The edit dialog's fields, as they were when it opened, plus what was typed.
#[derive(Clone, PartialEq, Eq)]
pub struct EditForm {
    pub user_id: String,
    pub fields: Vec<EditField>,
}

/// What [`crate::Command::SaveProfile`] takes.
pub type ProfileEdit = EditForm;

impl fmt::Debug for EditField {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditField")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for EditForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EditForm")
            .field("user_id", &self.user_id)
            .finish_non_exhaustive()
    }
}

/// A profile value as shown and typed: Slack sends them HTML-escaped.
pub(crate) fn text(value: &str) -> String {
    crate::mrkdwn::unescape(value.trim())
}

fn field(id: FieldId, label: &str, kind: InputKind, value: Option<&String>) -> EditField {
    let value = value.map(|v| text(v)).unwrap_or_default();
    EditField {
        id,
        label: label.into(),
        hint: String::new(),
        kind,
        initial: value.clone(),
        value,
        limit: None,
        options: Vec::new(),
        enabled: true,
        reason: None,
        alt: String::new(),
        locked: false,
    }
}

impl EditForm {
    /// Custom fields are locked until [`EditForm::allow_custom`].
    pub(crate) fn new(user_id: &str, p: &FullProfile, team: Option<&TeamProfile>) -> Self {
        use FieldId as Id;
        let standard = |id, label, value: &Option<String>, limit| EditField {
            limit,
            ..field(id, label, InputKind::Text, value.as_ref())
        };
        let mut fields = vec![
            standard(Id::FullName, "Full name", &p.real_name, Some(NAME_MAX)),
            standard(
                Id::DisplayName,
                "Display name",
                &p.display_name,
                Some(DISPLAY_NAME_MAX),
            ),
            standard(Id::Title, "Title", &p.title, None),
            standard(Id::Phone, "Phone", &p.phone, None),
        ];
        for (_, def) in team.map(ordered).unwrap_or_default() {
            let (kind, limit) = match def.kind {
                FieldKind::LongText => (InputKind::LongText, Some(LONG_TEXT_MAX)),
                FieldKind::Link => (InputKind::Link, Some(TEXT_MAX)),
                FieldKind::Date => (InputKind::Date, None),
                FieldKind::OptionsList => (InputKind::Options, None),
                _ => (InputKind::Text, Some(TEXT_MAX)),
            };
            let known = p.fields.get(&def.id);
            let reason = if def.is_scim || def.is_protected {
                Some(MANAGED)
            } else if matches!(def.kind, FieldKind::User | FieldKind::Tags) {
                Some(IN_SLACK)
            } else {
                None
            };
            fields.push(EditField {
                hint: def.hint.clone(),
                limit,
                options: def.possible_values.clone(),
                enabled: reason.is_none(),
                reason,
                alt: known.map(|f| f.alt.clone()).unwrap_or_default(),
                ..field(
                    Id::Custom(def.id.clone()),
                    &def.label,
                    kind,
                    known.map(|f| &f.value),
                )
            });
        }
        EditForm {
            user_id: user_id.into(),
            fields,
        }
    }

    /// Locks every custom field unless this run may send them.
    pub(crate) fn allow_custom(&mut self, allowed: bool) {
        for f in &mut self.fields {
            if !allowed && matches!(f.id, FieldId::Custom(_)) {
                f.locked = true;
                f.enabled = false;
                f.reason.get_or_insert(IN_SLACK);
            }
        }
    }

    /// Puts `value` in field `id`; false when there is none or it is read only.
    pub fn set(&mut self, id: &FieldId, value: &str) -> bool {
        let found = self.fields.iter_mut().find(|f| f.id == *id && f.enabled);
        let Some(f) = found else {
            return false;
        };
        f.value = value.into();
        true
    }

    fn changed(&self) -> impl Iterator<Item = &EditField> {
        self.fields
            .iter()
            .filter(|f| f.enabled && !f.locked && f.value.trim() != f.initial)
    }

    /// Whether Save would send anything.
    pub fn is_changed(&self) -> bool {
        self.changed().next().is_some()
    }

    /// What is wrong with the changed fields, in their order.
    pub fn check(&self) -> Vec<(FieldId, String)> {
        self.changed()
            .filter_map(|f| Some((f.id.clone(), wrong(f)?)))
            .collect()
    }

    /// The changed keys only; an empty string clears one.
    pub fn diff(&self) -> ProfileChange {
        let mut change = ProfileChange::default();
        for f in self.changed() {
            let value = sent(f);
            match &f.id {
                FieldId::FullName => change.real_name = Some(value),
                FieldId::DisplayName => change.display_name = Some(value),
                FieldId::Title => change.title = Some(value),
                FieldId::Phone => change.phone = Some(value),
                FieldId::Custom(id) => {
                    let alt = if value.is_empty() {
                        String::new()
                    } else {
                        f.alt.clone()
                    };
                    change.fields.insert(id.clone(), FieldValue { value, alt });
                }
            }
        }
        change
    }

    /// Whether `answer` still holds the old value of something `change` sent.
    pub(crate) fn not_taken(&self, change: &ProfileChange, answer: &FullProfile) -> bool {
        self.fields.iter().any(|f| {
            let (sent, now) = match &f.id {
                FieldId::FullName => (&change.real_name, &answer.real_name),
                FieldId::DisplayName => (&change.display_name, &answer.display_name),
                FieldId::Title => (&change.title, &answer.title),
                FieldId::Phone => (&change.phone, &answer.phone),
                FieldId::Custom(id) => {
                    let sent = change.fields.get(id).map(|v| v.value.as_str());
                    let now = answer.fields.get(id).map(|v| v.value.as_str());
                    return held(sent, now, &f.initial);
                }
            };
            held(sent.as_deref(), now.as_deref(), &f.initial)
        })
    }
}

fn held(sent: Option<&str>, now: Option<&str>, old: &str) -> bool {
    let now = text(now.unwrap_or_default());
    sent.is_some_and(|sent| now != sent && now == old)
}

/// The value of `f` as it goes to Slack.
fn sent(f: &EditField) -> String {
    let value = f.value.trim();
    match f.kind {
        InputKind::Link => link_url(value).unwrap_or_else(|| value.into()),
        _ => value.into(),
    }
}

fn wrong(f: &EditField) -> Option<String> {
    let value = f.value.trim();
    let name = matches!(f.id, FieldId::FullName | FieldId::DisplayName);
    if name && value.is_empty() && !f.value.is_empty() {
        return Some("A name cannot be only spaces.".into());
    }
    if f.id == FieldId::FullName && value.is_empty() {
        return Some("Enter your full name.".into());
    }
    if value.is_empty() {
        return None;
    }
    if let Some(max) = f.limit.filter(|max| value.chars().count() > *max) {
        return Some(format!("Use at most {max} characters."));
    }
    if name && value.starts_with('@') {
        return Some("A name cannot start with @.".into());
    }
    if name && has_address(value) {
        return Some("A name cannot contain a web address.".into());
    }
    match f.kind {
        InputKind::Link if link_url(value).is_none() => Some("Enter a web address.".into()),
        InputKind::Date if !is_date(value) => Some("Enter a date as YYYY-MM-DD.".into()),
        InputKind::Options if !f.options.iter().any(|o| o == value) => {
            Some("Pick one of the options.".into())
        }
        _ => None,
    }
}

fn has_address(value: &str) -> bool {
    let lower = value.to_lowercase();
    lower.contains("://") || lower.split_whitespace().any(|w| w.starts_with("www."))
}

fn is_date(value: &str) -> bool {
    value.len() == 10 && NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
}

/// What to say when Slack did not save: never a value that was sent.
pub(crate) fn save_error(e: &Error) -> &'static str {
    let code = match e {
        Error::Slack { code } => code.as_str(),
        Error::RateLimited { .. } => "ratelimited",
        Error::Http(_) => return "Cannot reach Slack. Your profile was not saved.",
        _ => "",
    };
    match code {
        "reserved_name" => "That name is reserved. Choose another.",
        "name_not_allowed" => "A name cannot contain a web address.",
        "invalid_starts_with_at" => "A name cannot start with @.",
        "username_same" => "That name is already taken as a username.",
        "not_admin" | "no_permission" | "permission_denied" | "cannot_update_admin_user" => {
            "Your workspace does not let you change this. Ask an admin."
        }
        "org_login_required" => "Sign in to your organization again to change this.",
        "too_long" => "One of the values is too long.",
        "ratelimited" => "Too many changes. Try again in a minute.",
        "partial_profile_set_failed" => "Slack saved only part of the changes.",
        _ => "Couldn't save your profile.",
    }
}
