//! API values the tests build.

use slack_api::{Bookmark, Message, PinnedItem};

pub fn msg(ts: &str, user: &str, pinned_to: &[&str]) -> Message {
    Message {
        ts: ts.into(),
        user: Some(user.into()),
        text: format!("text {ts}"),
        pinned_to: pinned_to.iter().map(|c| c.to_string()).collect(),
        ..Default::default()
    }
}

pub fn pin(message: Message, by: &str, created: i64) -> PinnedItem {
    PinnedItem {
        created: Some(created),
        created_by: Some(by.into()),
        message,
    }
}

pub fn bookmark(id: &str, title: &str, rank: &str, parent: Option<&str>) -> Bookmark {
    Bookmark {
        id: id.into(),
        title: title.into(),
        link: Some(format!("https://example.com/{id}")),
        emoji: None,
        icon_url: None,
        kind: "link".into(),
        rank: rank.into(),
        parent_id: parent.map(Into::into),
    }
}
