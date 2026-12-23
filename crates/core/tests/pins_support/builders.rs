//! API values the tests build.

use slack_api::{Bookmark, Message, PinnedItem, RichTextBlock};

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

/// The options of the fake app that hold `query`.
pub fn suggested(query: &str) -> Vec<slack_api::OptionGroup> {
    let option = |t: &str| slack_api::ElementOption {
        text: t.to_string().into(),
        description: None,
        value: Some(slack_api::ElementValue(t.into())),
        url: None,
        raw: slack_api::ElementValue(
            serde_json::json!({"text": {"type": "plain_text", "text": t}, "value": t}).to_string(),
        ),
    };
    let hits = ["Alpha", "Alder", "Beta"];
    let hits = hits
        .iter()
        .filter(|t| t.to_lowercase().contains(&query.to_lowercase()));
    vec![slack_api::OptionGroup {
        label: None,
        options: hits.map(|t| option(t)).collect(),
    }]
}

/// One `chat.command`.
#[derive(Debug, Clone, PartialEq)]
pub struct CommandCall {
    pub channel: String,
    pub command: String,
    pub disp: String,
    pub args: Option<Vec<RichTextBlock>>,
    pub thread_ts: Option<String>,
    pub client_token: String,
}

/// (channel, blocks, thread) of one `chat.scheduleMessage` of blocks.
pub type SchedBlocks = (String, Vec<RichTextBlock>, Option<String>);

/// One `chat.postMessage` of blocks.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockPost {
    pub channel: String,
    pub blocks: Vec<RichTextBlock>,
    pub client_msg_id: String,
    pub thread_ts: Option<String>,
    pub broadcast: bool,
}
