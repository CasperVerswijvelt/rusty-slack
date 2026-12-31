//! The people the fake knows.

use super::ME;
use slack_api::User;
use slack_store::UserRecord;

/// (id, handle, real name, display name, bot, deleted)
pub(super) const PEOPLE: [(&str, &str, &str, &str, bool, bool); 6] = [
    (ME, "me", "Hope Me", "", false, false),
    ("U1", "ada", "Ada Lovelace", "ada", false, false),
    ("U2", "grace", "Grace Hopper", "", false, false),
    ("U3", "hopkins", "Johns Hopkins", "Hop", false, false),
    ("U4", "hopbot", "Hop Bot", "", true, false),
    ("U5", "hopeless", "Hope Less", "", false, true),
];

pub(super) fn record(id: &str) -> UserRecord {
    let p = PEOPLE.iter().find(|p| p.0 == id).expect("known user");
    UserRecord {
        id: p.0.into(),
        name: p.1.into(),
        real_name: p.2.into(),
        display_name: p.3.into(),
        avatar_url: None,
        is_bot: p.4,
        deleted: p.5,
        ..Default::default()
    }
}

pub(super) fn user(id: &str) -> User {
    let r = record(id);
    let some = |s: String| Some(s).filter(|s| !s.is_empty());
    User {
        id: r.id,
        name: r.name,
        real_name: some(r.real_name),
        display_name: some(r.display_name),
        is_bot: r.is_bot,
        deleted: r.deleted,
        avatar_url: None,
        ..Default::default()
    }
}
