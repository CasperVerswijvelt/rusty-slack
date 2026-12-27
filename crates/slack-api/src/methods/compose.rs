//! Composer calls: messages as `rich_text` blocks, `/me`, slash commands and user groups.
//! `chat.command` and `client.appCommands` are web-only; the docs reference ("Phase 8:
//! composer, details, notifications") has the shapes.

use serde_json::Value;

use crate::client::Client;
use crate::error::{Error, Result};
use crate::types::{
    Bot, CommandReply, Gif, Message, PostedMessage, RichTextBlock, ScheduledMessage, SlashCommand,
    UserGroup, bool_at, flag_at, need_obj, needed, str_at, ts_at,
};

/// GIFs asked for at once, as the web client does.
const GIF_LIMIT: &str = "50";
/// The pref that lets members use the GIF picker.
const GIF_PREF: &str = "allow_native_gif_picker";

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
        let sent = Message {
            rich_text: blocks.to_vec(),
            client_msg_id: Some(client_msg_id.to_owned()),
            thread_ts: thread_ts.map(str::to_owned),
            ..Message::default()
        };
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
        let read = |v: &Value| PostedMessage::read(v, channel, sent);
        self.post("chat.postMessage", channel, &params, read).await
    }

    /// The GIF picker's results for `query` (`gif.search`), or the featured ones without a
    /// query (`gif.featured`). Web-only. One page: neither method has a cursor.
    pub async fn gifs(&self, query: &str) -> Result<Vec<Gif>> {
        let limit = ("limit", GIF_LIMIT);
        let (method, params) = match query {
            "" => ("gif.featured", vec![limit]),
            _ => ("gif.search", vec![("query", query), limit]),
        };
        self.call_for(method, &params, "gifs", Gif::list_from).await
    }

    /// Whether the workspace `team` lets its members use the GIF picker: its
    /// `allow_native_gif_picker` pref (`client.extras`), or on Enterprise `grid` the one the
    /// org locked (`enterprise.prefs.get`). Web-only. Off when Slack does not name it, as in
    /// the web client.
    pub async fn gif_picker_allowed(&self, team: &str, grid: bool) -> Result<bool> {
        if grid {
            let locked = |v: &Value| v.get("locked_prefs").is_some_and(|p| bool_at(p, GIF_PREF));
            return self.call_with("enterprise.prefs.get", &[], locked).await;
        }
        let read = |v: &Value| gif_pref(v, team);
        let params = [("extras", r#"["team_prefs"]"#)];
        self.call_for("client.extras", &params, "team_prefs", read)
            .await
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
        let read = |v: &Value| ScheduledMessage::from_schedule(v, channel, post_at, "");
        self.call_with("chat.scheduleMessage", &params, read).await
    }

    /// `chat.meMessage` (`/me text`); the new message's ts, empty when Slack did not
    /// name it.
    pub async fn me_message(&self, channel: &str, text: &str) -> Result<String> {
        let params = [("channel", channel), ("text", text)];
        let read = |v: &Value| needed(v, "ts", "a ts", ts_at(v, "ts")).unwrap_or_default();
        self.call_with("chat.meMessage", &params, read).await
    }

    /// `chat.command` (web-only): runs `command` (the matched name) as typed (`disp`). The
    /// arguments go as `blocks`; blank arguments send none. `client_token` lets a modal the
    /// command opens be matched to this call. Never repeated: an app must not run twice, and the
    /// token would be too old. A Slack error keeps its code.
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
        let body: Value = self.send_once("chat.command", &params).await?.read()?;
        Ok(CommandReply {
            response: str_at(&body, "response"),
        })
    }

    /// The slash command list from `client.appCommands` (web-only, every app's commands),
    /// or `commands.list` when Slack does not know that method. Sorted by name.
    pub async fn app_commands(&self) -> Result<Vec<SlashCommand>> {
        let read = SlashCommand::list_from;
        match self
            .call_for("client.appCommands", &[], "commands", read)
            .await
        {
            Err(Error::Slack { code }) if code == "unknown_method" => {
                self.call_for("commands.list", &[], "commands", read).await
            }
            other => other,
        }
    }

    /// `bots.info`: the name, app and icon behind a message's `bot_id`.
    pub async fn bot_info(&self, bot: &str) -> Result<Bot> {
        let read = |v: &Value| need_obj(v, "bot").map(Bot::from_value);
        self.call_for("bots.info", &[("bot", bot)], "bot", read)
            .await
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
        self.call_for(
            "usergroups.list",
            &params,
            "usergroups",
            UserGroup::list_from,
        )
        .await
    }
}

/// The GIF picker pref of `team` in a `client.extras` reply. One of the workspace wins over the
/// shared ones.
pub(crate) fn gif_pref(v: &Value, team: &str) -> Option<bool> {
    let prefs = need_obj(v, "team_prefs")?;
    let own = prefs.get("workspace_prefs").and_then(|w| w.get(team));
    let named = [own, prefs.get("toplevel_prefs")];
    let holder = (named.into_iter().flatten()).find(|p| flag_at(p, GIF_PREF).is_some());
    Some(holder.is_some_and(|p| bool_at(p, GIF_PREF)))
}

fn blocks_json(blocks: &[RichTextBlock]) -> Result<String> {
    Ok(serde_json::to_string(blocks)?)
}
