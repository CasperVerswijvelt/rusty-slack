//! Composer calls: messages as `rich_text` blocks, `/me`, slash commands and user groups.
//! `chat.command` and `client.appCommands` are web-only; the docs reference ("Phase 8:
//! composer, details, notifications") has the shapes.

use serde_json::Value;

use crate::client::Client;
use crate::error::{Error, Result};
use crate::types::{
    Bot, ButtonPress, CommandReply, Gif, Message, PostedMessage, RichTextBlock, ScheduledMessage,
    SlashCommand, UserGroup, bool_at, str_at,
};

/// GIFs asked for at once, as the web client does.
const GIF_LIMIT: &str = "50";

impl Client {
    /// `chat.postMessage` as the web client sends it: `blocks` and `client_msg_id`, no `text`
    /// (Slack derives it). `reply_broadcast` is only sent with a `thread_ts`.
    pub async fn post_blocks(
        &self,
        channel: &str,
        blocks: &[RichTextBlock],
        client_msg_id: &str,
        thread_ts: Option<&str>,
        broadcast: bool,
    ) -> Result<PostedMessage> {
        self.post_gifs(channel, blocks, &[], client_msg_id, thread_ts, broadcast)
            .await
    }

    /// [`Client::post_blocks`] with GIFs from the picker, one attachment each. `blocks` may be
    /// empty then.
    pub async fn post_gifs(
        &self,
        channel: &str,
        blocks: &[RichTextBlock],
        gifs: &[Gif],
        client_msg_id: &str,
        thread_ts: Option<&str>,
        broadcast: bool,
    ) -> Result<PostedMessage> {
        let blocks = blocks_json(blocks)?;
        let attachments = (!gifs.is_empty())
            .then(|| Value::from_iter(gifs.iter().map(Gif::attachment)).to_string());
        let mut params = vec![
            ("channel", channel),
            ("blocks", blocks.as_str()),
            ("client_msg_id", client_msg_id),
        ];
        if let Some(attachments) = &attachments {
            params.push(("attachments", attachments.as_str()));
        }
        if let Some(thread_ts) = thread_ts {
            params.push(("thread_ts", thread_ts));
            if broadcast {
                params.push(("reply_broadcast", "true"));
            }
        }
        let mut body: Value = self.call("chat.postMessage", &params).await?;
        let ts = str_at(&body, "ts")
            .or_else(|| body.get("message").and_then(|m| str_at(m, "ts")))
            .ok_or_else(|| missing("ts"))?;
        let mut message = body
            .get_mut("message")
            .map(Value::take)
            .filter(Value::is_object)
            .ok_or_else(|| missing("message"))?;
        if str_at(&message, "ts").is_none() {
            message["ts"] = Value::from(ts.as_str());
        }
        Ok(PostedMessage {
            channel: str_at(&body, "channel").unwrap_or_else(|| channel.to_owned()),
            ts,
            message: serde_json::from_value::<Message>(message)?,
        })
    }

    /// The GIF picker's results for `query` (`gif.search`), or the featured ones without a
    /// query (`gif.featured`). Web-only. One page: neither method has a cursor.
    pub async fn gifs(&self, query: &str) -> Result<Vec<Gif>> {
        let body: Value = if query.is_empty() {
            self.call("gif.featured", &[("limit", GIF_LIMIT)]).await?
        } else {
            self.call("gif.search", &[("query", query), ("limit", GIF_LIMIT)])
                .await?
        };
        Gif::list_from(&body).ok_or_else(|| missing("gifs"))
    }

    /// Whether the workspace `team` lets its members use the GIF picker: its
    /// `allow_native_gif_picker` pref (`client.extras`), or on Enterprise `grid` the one the
    /// org locked (`enterprise.prefs.get`). Web-only. Off when Slack does not name it, as in
    /// the web client.
    pub async fn gif_picker_allowed(&self, team: &str, grid: bool) -> Result<bool> {
        const PREF: &str = "allow_native_gif_picker";
        if grid {
            let body: Value = self.call("enterprise.prefs.get", &[]).await?;
            let prefs = body.get("locked_prefs");
            return Ok(prefs.is_some_and(|p| bool_at(p, PREF)));
        }
        let body: Value = self
            .call("client.extras", &[("extras", r#"["team_prefs"]"#)])
            .await?;
        let prefs = body
            .get("team_prefs")
            .ok_or_else(|| missing("team_prefs"))?;
        // A pref of the workspace wins over the shared ones.
        let own = prefs.get("workspace_prefs").and_then(|w| w.get(team));
        let named = [own, prefs.get("toplevel_prefs")];
        let holder = named.into_iter().flatten().find(|p| p.get(PREF).is_some());
        Ok(holder.is_some_and(|p| bool_at(p, PREF)))
    }

    /// `chat.update` with new `blocks` and no `text`.
    pub async fn update_blocks(
        &self,
        channel: &str,
        ts: &str,
        blocks: &[RichTextBlock],
    ) -> Result<()> {
        let blocks = blocks_json(blocks)?;
        let params = [
            ("channel", channel),
            ("ts", ts),
            ("blocks", blocks.as_str()),
        ];
        self.call_ok("chat.update", &params).await
    }

    /// `chat.scheduleMessage` of `blocks` at `post_at` (unix seconds), a reply when
    /// `thread_ts`. The text is the one Slack derived, empty when the answer has none.
    pub async fn schedule_blocks(
        &self,
        channel: &str,
        post_at: i64,
        blocks: &[RichTextBlock],
        thread_ts: Option<&str>,
    ) -> Result<ScheduledMessage> {
        let at = post_at.to_string();
        let blocks = blocks_json(blocks)?;
        let mut params = vec![
            ("channel", channel),
            ("post_at", at.as_str()),
            ("blocks", blocks.as_str()),
        ];
        if let Some(thread_ts) = thread_ts {
            params.push(("thread_ts", thread_ts));
        }
        let body: Value = self.call("chat.scheduleMessage", &params).await?;
        ScheduledMessage::from_schedule(&body, channel, post_at, "")
            .ok_or_else(|| missing("scheduled_message_id"))
    }

    /// `chat.meMessage` (`/me text`); the new message's ts.
    pub async fn me_message(&self, channel: &str, text: &str) -> Result<String> {
        let params = [("channel", channel), ("text", text)];
        let body: Value = self.call("chat.meMessage", &params).await?;
        str_at(&body, "ts").ok_or_else(|| missing("ts"))
    }

    /// `chat.command` (web-only): runs `command` (the matched name) as typed (`disp`). The
    /// arguments go as `blocks`; blank arguments send none. `client_token` lets a modal the
    /// command opens be matched to this call. A Slack error keeps its code.
    pub async fn chat_command(
        &self,
        channel: &str,
        command: &str,
        disp: &str,
        args: Option<&[RichTextBlock]>,
        thread_ts: Option<&str>,
        client_token: &str,
    ) -> Result<CommandReply> {
        let args = args
            .filter(|a| !a.iter().all(RichTextBlock::is_blank))
            .map(blocks_json)
            .transpose()?;
        let mut params = vec![
            ("channel", channel),
            ("command", command),
            ("disp", disp),
            ("client_token", client_token),
        ];
        if let Some(args) = &args {
            params.push(("blocks", args.as_str()));
        }
        if let Some(thread_ts) = thread_ts {
            params.push(("thread_ts", thread_ts));
        }
        let body: Value = self.call("chat.command", &params).await?;
        Ok(CommandReply {
            response: str_at(&body, "response"),
        })
    }

    /// The slash command list from `client.appCommands` (web-only, every app's commands),
    /// or `commands.list` when Slack does not know that method. Sorted by name.
    pub async fn app_commands(&self) -> Result<Vec<SlashCommand>> {
        let body: Value = match self.call("client.appCommands", &[]).await {
            Err(Error::Slack { code }) if code == "unknown_method" => {
                self.call("commands.list", &[]).await?
            }
            other => other?,
        };
        Ok(SlashCommand::list_from(&body))
    }

    /// `bots.info`: the name, app and icon behind a message's `bot_id`.
    pub async fn bot_info(&self, bot: &str) -> Result<Bot> {
        let body: Value = self.call("bots.info", &[("bot", bot)]).await?;
        body.get("bot")
            .map(Bot::from_value)
            .ok_or_else(|| missing("bot"))
    }

    /// `blocks.actions` (web-only): presses a button in an attachment of an ephemeral message.
    /// The app answers over the gateway: an edited, deleted or new message.
    pub async fn press_button(&self, p: &ButtonPress) -> Result<()> {
        let container = serde_json::json!({
            "type": "message_attachment",
            "message_ts": p.ts,
            "attachment_id": p.attachment_id,
            "channel_id": p.channel,
            "is_ephemeral": true,
        })
        .to_string();
        let actions = format!("[{}]", p.action.0);
        let mut params = vec![
            ("service_id", p.bot_id.as_str()),
            ("service_team_id", p.team_id.as_str()),
            ("actions", actions.as_str()),
            ("container", container.as_str()),
            ("client_token", p.client_token.as_str()),
            ("state", r#"{"values":{}}"#),
        ];
        if let Some(app) = &p.app_id {
            params.push(("app_id", app));
        }
        self.call_ok("blocks.actions", &params).await
    }

    /// `usergroups.list` of enabled groups with their counts, and their members when
    /// `include_users`.
    pub async fn usergroups_list(&self, include_users: bool) -> Result<Vec<UserGroup>> {
        let params = [
            ("include_count", "true"),
            ("include_disabled", "false"),
            (
                "include_users",
                if include_users { "true" } else { "false" },
            ),
        ];
        let body: Value = self.call("usergroups.list", &params).await?;
        Ok(UserGroup::list_from(&body))
    }
}

fn blocks_json(blocks: &[RichTextBlock]) -> Result<String> {
    Ok(serde_json::to_string(blocks)?)
}

/// A reply that lacks a field the call cannot go on without.
fn missing(field: &str) -> Error {
    Error::Decode(serde::de::Error::custom(format!("no {field} in the reply")))
}
