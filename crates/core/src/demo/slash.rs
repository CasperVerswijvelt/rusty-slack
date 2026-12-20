//! Demo slash commands: two app commands and a short fake reply for `chat.command`. The
//! built-ins' calls are answered in `slack/mod.rs` (nothing leaves the process).

use slack_api::{CommandKind, CommandReply, SlashCommand};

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
        "giphy" => "Giphy is not connected in the demo.".to_string(),
        "remind" => "Okay, I will remind you. (Demo: nothing is scheduled.)".to_string(),
        other => format!("The demo does not run /{other}."),
    };
    CommandReply {
        response: Some(response),
    }
}
