//! Demo slash commands: two app commands and a short fake reply for `chat.command`,
//! or for `/giphy` a preview with buttons. The
//! built-ins' calls are answered in `slack/mod.rs` (nothing leaves the process).

use serde_json::json;
use slack_api::{
    BlockAction, Bot, CommandKind, CommandReply, Container, Event, Message, SlashCommand,
};

fn app(name: &str, app: &str, desc: &str, usage: &str) -> SlashCommand {
    SlashCommand {
        name: format!("/{name}"),
        desc: desc.into(),
        usage: usage.into(),
        kind: CommandKind::App,
        app_name: Some(app.into()),
        aliases: Vec::new(),
        canonical_name: None,
        runnable_in_thread: true,
    }
}

/// `/giphy` and `/poll`, as `client.appCommands` would list them.
pub(super) fn commands() -> Vec<SlashCommand> {
    vec![
        app("giphy", "Giphy", "Post a random GIF", "[search term]"),
        app(
            "poll",
            "Polly",
            "Create a poll",
            "\"Question\" \"Option 1\"",
        ),
    ]
}

/// The reply a command gets: Slack's server does the work, the demo only acknowledges.
pub(super) fn reply(command: &str) -> CommandReply {
    let response = match command.trim_start_matches('/') {
        "poll" => "Polly is not connected in the demo, so no poll was created.".to_string(),
        "remind" => "Okay, I will remind you. (Demo: nothing is scheduled.)".to_string(),
        other => format!("The demo does not run /{other}."),
    };
    CommandReply {
        response: Some(response),
    }
}

/// `/giphy`'s ephemeral preview, in the shape Giphy sends.
pub(super) fn giphy(channel: &str, ts: &str, thread_ts: Option<&str>) -> Event {
    Event::Message {
        channel: channel.into(),
        message: preview(ts, thread_ts, "landscape", 720, 540),
    }
}

pub(super) fn giphy_bot() -> Bot {
    Bot {
        name: Some("giphy".into()),
        app_id: None,
        image: Some("demo:avatar-9".into()),
    }
}

/// Shuffle changes the preview, Send and Cancel remove it. Nothing is posted.
/// `None` for a control elsewhere.
pub(super) fn giphy_pressed(p: &BlockAction) -> Option<Event> {
    let Container::Attachment { channel, ts, .. } = &p.container else {
        return None;
    };
    if p.app.bot_id != "BDEMOGIPHY" {
        return None;
    }
    let channel = channel.clone();
    // As Giphy does, a button's value names the thread.
    let action: serde_json::Value = serde_json::from_str(&p.action.0).unwrap_or_default();
    Some(if action["action_id"] == "shuffle" {
        Event::MessageChanged {
            channel,
            message: preview(ts, action["value"].as_str(), "square", 600, 600),
        }
    } else {
        Event::MessageDeleted {
            channel,
            ts: ts.clone(),
        }
    })
}

fn preview(ts: &str, thread_ts: Option<&str>, image: &str, w: u32, h: u32) -> Message {
    let button = |id: &str, label: &str, style: Option<&str>| {
        json!({"type": "button", "action_id": id, "style": style, "value": thread_ts,
            "text": {"type": "plain_text", "text": label, "emoji": true}})
    };
    serde_json::from_value(json!({
        "type": "message", "subtype": "bot_message", "text": "", "bot_id": "BDEMOGIPHY",
        "ts": ts, "thread_ts": thread_ts, "is_ephemeral": true,
        "attachments": [{"id": 1, "blocks": [
            {"type": "image", "image_url": format!("demo:image-{image}"), "alt_text": "whiplash",
                "title": {"type": "plain_text", "text": "whiplash"},
                "image_width": w, "image_height": h},
            {"type": "actions", "block_id": "giphy:ephemeral_preview", "elements": [
                button("post", "Send", Some("primary")),
                button("shuffle", "Shuffle", None),
                button("cancel", "Cancel", None),
            ]},
        ]}],
    }))
    .expect("the demo preview reads as a message")
}
