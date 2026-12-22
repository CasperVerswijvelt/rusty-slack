//! `edge-pictures`: whether the edge people search sends picture fields. Counts only: nothing
//! from a reply, not even a key name, reaches the output.

use crate::policy::Refusal;
use serde_json::{Value, json};

/// The search query: exactly one ASCII letter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Letter(String);

impl Letter {
    /// The refusal does not repeat what was given.
    pub fn parse(s: &str) -> Result<Self, Refusal> {
        match s.as_bytes() {
            [b] if b.is_ascii_alphabetic() => Ok(Self(s.to_owned())),
            _ => Err(Refusal::new("edge-pictures needs exactly one letter a-z")),
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// How many of `users` carry each picture field, how many of those URLs `loads` refuses, and how
/// many users are deleted or bots.
pub fn counts(users: &[Value], loads: impl Fn(&str) -> bool) -> Value {
    let count = |has: &dyn Fn(&Value) -> bool| users.iter().filter(|u| has(u)).count();
    let with = |key: &str, test: &dyn Fn(&str) -> bool| {
        count(&|u| {
            u["profile"][key]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && test(s))
        })
    };
    let filled = |key: &str| with(key, &|_| true);
    let refused = |key: &str| with(key, &|url| !loads(url));
    json!({
        "users": users.len(),
        "with_profile": count(&|u| u["profile"].is_object()),
        "with_image_48": filled("image_48"),
        "with_image_72": filled("image_72"),
        "with_image_192": filled("image_192"),
        "with_avatar_hash": filled("avatar_hash"),
        "refused_image_48": refused("image_48"),
        "refused_image_72": refused("image_72"),
        "refused_image_192": refused("image_192"),
        "deleted": count(&|u| u["deleted"] == true),
        "bots": count(&|u| u["is_bot"] == true),
    })
}
