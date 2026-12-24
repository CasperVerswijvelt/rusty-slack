//! The full profile (`users.profile.get`), the team's profile fields and a profile edit.
//! Profiles hold contact data, so their `Debug` shows no value.

use std::collections::BTreeMap;
use std::fmt;

use serde::Serialize;
use serde_json::Value;

use super::{bool_at, int_at, str_at, strs_at};

/// Everything a profile says; `None` when unset or not shown to you.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct FullProfile {
    pub real_name: Option<String>,
    pub display_name: Option<String>,
    pub title: Option<String>,
    pub phone: Option<String>,
    pub email: Option<String>,
    pub pronouns: Option<String>,
    /// `YYYY-MM-DD`.
    pub start_date: Option<String>,
    pub status_text: Option<String>,
    pub status_emoji: Option<String>,
    /// Unix seconds; 0 never.
    pub status_expiration: Option<i64>,
    /// 192 px, else 72 px.
    pub avatar_url: Option<String>,
    /// Custom fields by id, the empty ones left out.
    pub fields: BTreeMap<String, FieldValue>,
}

/// A custom field's value. A list of values reads as comma separated.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
pub struct FieldValue {
    pub value: String,
    /// The text shown for a link.
    pub alt: String,
}

/// The keys of a `users.profile.set`: what is `None` or absent stays as it is, an empty
/// string clears.
#[derive(Clone, Default, PartialEq, Eq, Serialize)]
pub struct ProfileChange {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub real_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phone: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, FieldValue>,
}

macro_rules! private {
    ($($name:ident),*) => {$(
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.debug_struct(stringify!($name)).finish_non_exhaustive()
            }
        }
    )*};
}
private!(FullProfile, FieldValue, ProfileChange);

impl FullProfile {
    /// The `profile` object of a reply; a field of the wrong type reads as missing.
    pub(crate) fn from_value(v: &Value) -> Self {
        Self {
            real_name: str_at(v, "real_name"),
            display_name: str_at(v, "display_name"),
            title: str_at(v, "title"),
            phone: str_at(v, "phone"),
            email: str_at(v, "email"),
            pronouns: str_at(v, "pronouns"),
            start_date: str_at(v, "start_date"),
            status_text: str_at(v, "status_text"),
            status_emoji: str_at(v, "status_emoji"),
            status_expiration: int_at(v, "status_expiration"),
            avatar_url: str_at(v, "image_192").or_else(|| str_at(v, "image_72")),
            // `null` and `[]` hold none.
            fields: v
                .get("fields")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(id, f)| Some((id.clone(), FieldValue::from_value(f)?)))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }
}

impl FieldValue {
    fn from_value(v: &Value) -> Option<Self> {
        let value = str_at(v, "value").unwrap_or_else(|| strs_at(v, "value").join(","));
        (!value.is_empty()).then(|| Self {
            value,
            alt: str_at(v, "alt").unwrap_or_default(),
        })
    }
}

/// The custom fields a team has and the sections they are in.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TeamProfile {
    pub fields: Vec<FieldDef>,
    pub sections: Vec<ProfileSection>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FieldDef {
    pub id: String,
    pub ordering: i64,
    pub label: String,
    pub hint: String,
    pub kind: FieldKind,
    /// The choices of an options list.
    pub possible_values: Vec<String>,
    /// Managed by the company's directory.
    pub is_scim: bool,
    pub is_protected: bool,
    pub is_hidden: bool,
    pub section_id: String,
}

/// A field's type; one not known here is text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum FieldKind {
    #[default]
    Text,
    LongText,
    Link,
    Date,
    OptionsList,
    /// Comma separated user ids.
    User,
    Tags,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileSection {
    pub id: String,
    pub label: String,
    pub order: i64,
    pub is_hidden: bool,
    pub section_type: String,
}

impl TeamProfile {
    /// The `profile` object of a `team.profile.get`; entries without an id are skipped.
    pub(crate) fn from_value(v: &Value) -> Self {
        let list = |key| v.get(key).and_then(Value::as_array).into_iter().flatten();
        let text = |v: &Value, key| str_at(v, key).unwrap_or_default();
        Self {
            fields: list("fields")
                .filter_map(|f| {
                    let options = f.get("options").unwrap_or(&Value::Null);
                    Some(FieldDef {
                        id: str_at(f, "id")?,
                        ordering: int_at(f, "ordering").unwrap_or(0),
                        label: text(f, "label"),
                        hint: text(f, "hint"),
                        kind: match text(f, "type").as_str() {
                            "long_text" => FieldKind::LongText,
                            "link" => FieldKind::Link,
                            "date" => FieldKind::Date,
                            "options_list" => FieldKind::OptionsList,
                            "user" => FieldKind::User,
                            "tags" => FieldKind::Tags,
                            _ => FieldKind::Text,
                        },
                        possible_values: strs_at(f, "possible_values"),
                        is_scim: bool_at(options, "is_scim"),
                        is_protected: bool_at(options, "is_protected"),
                        is_hidden: bool_at(f, "is_hidden"),
                        section_id: text(f, "section_id"),
                    })
                })
                .collect(),
            sections: list("sections")
                .filter_map(|s| {
                    Some(ProfileSection {
                        id: str_at(s, "id")?,
                        label: text(s, "label"),
                        order: int_at(s, "order").unwrap_or(0),
                        is_hidden: bool_at(s, "is_hidden"),
                        section_type: text(s, "section_type"),
                    })
                })
                .collect(),
        }
    }
}
