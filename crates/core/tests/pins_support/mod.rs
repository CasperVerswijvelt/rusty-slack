//! A fake Slack for the pins and bookmarks tests: one channel C1 and one DM D1 with four
//! messages each, pins and bookmarks lists the test sets, writes it can hold or refuse, and a
//! channel-fed gateway. Paused tokio time, no network.

#![allow(dead_code)]

use slack_api::{
    AuthTest, Bookmark, CompletedUpload, Conversation, ConversationCounts,
    ConversationKind as ConvKind, Counts, Event, GatewayEvent, HistoryPage, Message, PinnedItem,
    PostedMessage, RichTextBlock, ScheduledMessage, SlashCommand, SubmitReply, Team, ThreadCounts,
    UploadSlot, User, UserBoot, View, ViewClose, ViewSubmit,
};
use slack_core::*;
use slack_store::{Store, WorkspaceRecord};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

mod builders;
pub use builders::*;
mod dialogs;
pub use dialogs::*;
mod run;
pub use run::*;

pub const ME: &str = "U0";
pub const T1: &str = "1700000100.000000";
pub const T2: &str = "1700000200.000000";
pub const T3: &str = "1700000300.000000";
pub const T4: &str = "1700000400.000000";

#[derive(Default)]
pub struct Shared {
    /// The messages every conversation's history holds (their `pinned_to` as set).
    pub history: Mutex<Vec<Message>>,
    pub pins: Mutex<Vec<PinnedItem>>,
    pub pins_calls: AtomicUsize,
    /// `pins_list` waits for `list_release` while set.
    pub list_hold: AtomicBool,
    pub list_release: Notify,
    /// (pinned, ts) of each `pins.add` and `pins.remove`.
    pub pin_writes: Mutex<Vec<(bool, String)>>,
    pub pin_hold: AtomicBool,
    pub pin_release: Notify,
    pub pin_fail: AtomicBool,
    pub bookmarks: Mutex<Vec<Bookmark>>,
    pub bookmark_calls: AtomicUsize,
    /// (channel, title, link) of each `bookmarks.add`.
    pub bookmark_writes: Mutex<Vec<(String, String, String)>>,
    pub add_hold: AtomicBool,
    pub add_release: Notify,
    pub add_fail: AtomicBool,
    /// What `users.prefs.get` answers; `None` is unsupported. `prefs_calls` counts the calls.
    pub prefs: Mutex<Option<serde_json::Map<String, serde_json::Value>>>,
    pub prefs_calls: AtomicUsize,
    /// The error code `chat.shareMessage` answers with; `None` shares.
    pub share_error: Mutex<Option<&'static str>>,
    /// (channel, ts, destination, note) of each `chat.shareMessage`.
    pub shares: Mutex<Vec<(String, String, String, String)>>,
    /// `chat.postMessage` works while set; (channel, text) of each post.
    pub post_ok: AtomicBool,
    pub posts: Mutex<Vec<(String, String)>>,
    /// C1 has unread messages while set.
    pub unread: AtomicBool,
    /// What `chat.scheduledMessages.list` holds, `sched_page` per page (0: one page).
    pub scheduled: Mutex<Vec<ScheduledMessage>>,
    pub sched_page: AtomicUsize,
    /// Each scheduled call in order: `list`, `schedule <channel> <text>`, `delete <id>`.
    pub sched_log: Mutex<Vec<String>>,
    /// The thread of each `chat.scheduleMessage` call, in order.
    pub sched_threads: Mutex<Vec<Option<String>>>,
    /// The error code `chat.scheduleMessage` answers with; `None` schedules.
    pub sched_error: Mutex<Option<&'static str>>,
    pub sched_delete_fail: AtomicBool,
    /// While set, a schedule of blocks waits for `sched_release`.
    pub sched_hold: AtomicBool,
    pub sched_release: Notify,
    /// Each `chat.postMessage` of blocks (`post_ok` and `post_hold` apply as for text).
    pub block_posts: Mutex<Vec<BlockPost>>,
    /// The GIFs of each `block_posts` entry that had some.
    pub gif_posts: Mutex<Vec<Vec<Gif>>>,
    /// What the GIF picker finds for any query; `None` fails. `gif_calls` has the queries.
    pub gifs: Mutex<Option<Vec<Gif>>>,
    pub gif_calls: Mutex<Vec<String>>,
    /// The workspace has the GIF picker off.
    pub gifs_off: AtomicBool,
    /// While set, a post of blocks waits for `post_release`.
    pub post_hold: AtomicBool,
    pub post_release: Notify,
    /// (channel, ts, blocks) of each `chat.update` of blocks; `update_fail` refuses them.
    pub block_updates: Mutex<Vec<(String, String, Vec<RichTextBlock>)>>,
    pub update_fail: AtomicBool,
    /// One per coming `chat.update` of blocks: it waits for its verdict, `false` refuses it.
    pub update_gates: Mutex<std::collections::VecDeque<tokio::sync::oneshot::Receiver<bool>>>,
    /// The same for each coming `conversations.history` and `.replies`: it waits.
    pub history_gates: Mutex<std::collections::VecDeque<tokio::sync::oneshot::Receiver<bool>>>,
    /// The same for each coming `chat.delete`.
    pub delete_gates: Mutex<std::collections::VecDeque<tokio::sync::oneshot::Receiver<bool>>>,
    /// `auth.test` fails: the sync never learns who is signed in.
    pub auth_fail: AtomicBool,
    /// (channel, blocks, thread) of each `chat.scheduleMessage` of blocks, answered without
    /// text as Slack may.
    pub sched_blocks: Mutex<Vec<SchedBlocks>>,
    /// (channel, initial_comment) of each `files.completeUploadExternal`; `complete_fail`
    /// refuses them.
    pub completed: Mutex<Vec<(String, Option<String>)>>,
    pub complete_fail: AtomicBool,
    /// What `usergroups.list` answers.
    pub groups: Mutex<Vec<slack_api::UserGroup>>,
    /// What edge `users/search` answers; `None` is unsupported. `edge_calls` has (scope,
    /// query, channel) of each call.
    pub edge_users: Mutex<Option<Vec<User>>>,
    pub edge_calls: Mutex<Vec<(String, String, Option<String>)>>,
    /// What `client.appCommands` answers; `None` is unsupported.
    pub commands: Mutex<Option<Vec<SlashCommand>>>,
    /// Each `chat.command`, and what it answers: an error code, else the response text.
    pub command_calls: Mutex<Vec<CommandCall>>,
    pub command_error: Mutex<Option<&'static str>>,
    /// `users.profile.set` of a status fails.
    pub status_fail: AtomicBool,
    /// Each `blocks.actions`.
    pub presses: Mutex<Vec<slack_api::BlockAction>>,
    /// The controls of ordinary messages work.
    pub app_actions: AtomicBool,
    /// Each `chat.attachmentAction`; the press gate and error count for it too.
    pub legacy_presses: Mutex<Vec<slack_api::AttachmentAction>>,
    /// Held: a press waits for its answer.
    pub press_gate: tokio::sync::Mutex<()>,
    /// A press fails with this code (`invalid_auth` is a dead session, `stalled` a timeout).
    pub press_error: Mutex<Option<&'static str>>,
    /// The query of each search in an external menu; `suggest_gates` holds the coming ones,
    /// `false` fails it. An app with the options Alpha, Alder and Beta answers.
    pub suggest_calls: Mutex<Vec<String>>,
    pub suggest_gates: Mutex<std::collections::VecDeque<tokio::sync::oneshot::Receiver<bool>>>,
    /// What `conversations.list` answers, on one page; empty is unsupported.
    pub browse: Mutex<Vec<slack_api::ChannelInfo>>,
    /// `bots.info` never answers.
    pub bot_hangs: std::sync::atomic::AtomicBool,
    pub command_response: Mutex<Option<String>>,
    /// The built-ins' calls in order, as words: `me C1 hi`, `presence away`, `dnd 30`,
    /// `dnd off`, `mute C1 true`, `invite C1 U3,U4`, `topic C1 text`.
    pub calls: Mutex<Vec<String>>,
    /// (text, emoji, expiration) of each status write.
    pub status_calls: Mutex<Vec<(String, String, i64)>>,
    pub views: Views,
}

impl Shared {
    /// T1 and T3 by U1 (Ann), T2 and T4 by U2 (Bob); none pinned.
    pub fn plain() -> Shared {
        let s = Shared::default();
        *s.history.lock().unwrap() = vec![
            msg(T1, "U1", &[]),
            msg(T2, "U2", &[]),
            msg(T3, "U1", &[]),
            msg(T4, "U2", &[]),
        ];
        s
    }
}

struct Fake {
    s: Arc<Shared>,
    realtime: Mutex<Option<Realtime>>,
}

fn user(id: &str) -> User {
    User {
        id: id.into(),
        name: id.to_lowercase(),
        display_name: match id {
            "U1" => Some("Ann".into()),
            "U2" => Some("Bob".into()),
            _ => None,
        },
        ..Default::default()
    }
}

fn conv(id: &str, name: &str, kind: ConvKind, user: Option<&str>) -> Conversation {
    Conversation {
        id: id.into(),
        name: name.into(),
        kind,
        is_private: false,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        is_general: None,
        user: user.map(Into::into),
        members: vec![],
        latest: None,
        last_read: None,
    }
}

fn counts(id: &str, unread: bool) -> ConversationCounts {
    ConversationCounts {
        id: id.into(),
        has_unreads: unread,
        mention_count: 0,
        latest: Some(T4.into()),
        last_read: Some(if unread { T1 } else { T4 }.into()),
    }
}

fn refused() -> slack_api::Error {
    slack_api::Error::Slack {
        code: "internal_error".into(),
    }
}

impl SlackSource for Fake {
    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        if self.s.auth_fail.load(Ordering::SeqCst) {
            return Err(refused());
        }
        Ok(AuthTest {
            user_id: ME.into(),
            team_id: "T1".into(),
            team: "Acme".into(),
            url: "https://acme.slack.com/".parse().unwrap(),
            user: None,
        })
    }
    async fn user_boot(&self) -> slack_api::Result<UserBoot> {
        Ok(UserBoot {
            self_user: user(ME),
            team: Team {
                id: "T1".into(),
                name: "Acme".into(),
                domain: None,
                url: None,
                icon: None,
            },
            channels: vec![conv("C1", "general", ConvKind::Channel, None)],
            ims: vec![conv("D1", "", ConvKind::Im, Some("U1"))],
            mpims: vec![],
            is_open: vec!["D1".into()],
            muted: Default::default(),
            channel_sort: None,
            enterprise_id: None,
            notify_prefs: Default::default(),
        })
    }
    async fn counts(&self) -> slack_api::Result<Counts> {
        Ok(Counts {
            channels: vec![counts("C1", self.s.unread.load(Ordering::SeqCst))],
            mpims: vec![],
            ims: vec![counts("D1", false)],
            threads: ThreadCounts::default(),
        })
    }
    async fn conversation_history(
        &self,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        let gate = self.s.history_gates.lock().unwrap().pop_front();
        if let Some(gate) = gate {
            let _ = gate.await;
        }
        Ok(HistoryPage {
            messages: self.s.history.lock().unwrap().clone(),
            has_more: false,
            next_cursor: None,
        })
    }
    async fn user_info(&self, id: &str) -> slack_api::Result<User> {
        Ok(user(id))
    }
    async fn history_range(
        &self,
        channel: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: bool,
        _: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history(channel, 0, None).await
    }
    async fn replies(
        &self,
        _: &str,
        _: &str,
        _: u32,
        _: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.conversation_history("", 0, None).await
    }
    async fn post_message(
        &self,
        channel: &str,
        text: &str,
        _: Option<&str>,
        _: bool,
    ) -> slack_api::Result<Message> {
        self.s
            .posts
            .lock()
            .unwrap()
            .push((channel.into(), text.into()));
        if !self.s.post_ok.load(Ordering::SeqCst) {
            return Err(refused());
        }
        Ok(msg("1700000900.000000", ME, &[]))
    }
    async fn post_blocks(
        &self,
        channel: &str,
        blocks: &[RichTextBlock],
        client_msg_id: &str,
        thread_ts: Option<&str>,
        broadcast: bool,
    ) -> slack_api::Result<PostedMessage> {
        let n = {
            let mut posts = self.s.block_posts.lock().unwrap();
            posts.push(BlockPost {
                channel: channel.into(),
                blocks: blocks.to_vec(),
                client_msg_id: client_msg_id.into(),
                thread_ts: thread_ts.map(Into::into),
                broadcast,
            });
            posts.len()
        };
        if self.s.post_hold.load(Ordering::SeqCst) {
            self.s.post_release.notified().await;
        }
        if !self.s.post_ok.load(Ordering::SeqCst) {
            return Err(refused());
        }
        let ts = format!("17000009{n:02}.000000");
        let message = Message {
            ts: ts.clone(),
            user: Some(ME.into()),
            text: "derived by Slack".into(),
            rich_text: blocks.to_vec(),
            client_msg_id: Some(client_msg_id.into()),
            ..Default::default()
        };
        Ok(PostedMessage {
            channel: channel.into(),
            ts,
            message,
        })
    }
    async fn gifs(&self, query: &str) -> slack_api::Result<Vec<Gif>> {
        self.s.gif_calls.lock().unwrap().push(query.into());
        self.s.gifs.lock().unwrap().clone().ok_or_else(refused)
    }
    async fn gif_picker_allowed(&self, _: &str, _: bool) -> slack_api::Result<bool> {
        Ok(!self.s.gifs_off.load(Ordering::SeqCst))
    }
    async fn post_gifs(
        &self,
        channel: &str,
        blocks: &[RichTextBlock],
        gifs: &[Gif],
        client_msg_id: &str,
        thread_ts: Option<&str>,
        broadcast: bool,
    ) -> slack_api::Result<PostedMessage> {
        self.s.gif_posts.lock().unwrap().push(gifs.to_vec());
        self.post_blocks(channel, blocks, client_msg_id, thread_ts, broadcast)
            .await
    }
    async fn update_blocks(
        &self,
        channel: &str,
        ts: &str,
        blocks: &[RichTextBlock],
    ) -> slack_api::Result<()> {
        self.s
            .block_updates
            .lock()
            .unwrap()
            .push((channel.into(), ts.into(), blocks.to_vec()));
        let gate = self.s.update_gates.lock().unwrap().pop_front();
        let taken = match gate {
            Some(gate) => gate.await.unwrap_or(false),
            None => !self.s.update_fail.load(Ordering::SeqCst),
        };
        if !taken {
            return Err(refused());
        }
        Ok(())
    }
    async fn schedule_blocks(
        &self,
        channel: &str,
        post_at: i64,
        blocks: &[RichTextBlock],
        thread_ts: Option<&str>,
    ) -> slack_api::Result<ScheduledMessage> {
        let n = {
            let mut s = self.s.sched_blocks.lock().unwrap();
            s.push((channel.into(), blocks.to_vec(), thread_ts.map(Into::into)));
            s.len()
        };
        let entry = format!("blocks {channel}");
        self.s.sched_log.lock().unwrap().push(entry);
        if self.s.sched_hold.load(Ordering::SeqCst) {
            self.s.sched_release.notified().await;
        }
        if let Some(code) = *self.s.sched_error.lock().unwrap() {
            return Err(slack_api::Error::Slack { code: code.into() });
        }
        let item = ScheduledMessage {
            id: format!("Qblocks{n}"),
            channel: channel.into(),
            post_at,
            text: String::new(),
            blocks: Vec::new(),
        };
        // The list has the text the answer lacks.
        let listed = ScheduledMessage {
            text: Doc::from_blocks(blocks).to_mrkdwn(),
            ..item.clone()
        };
        self.s.scheduled.lock().unwrap().push(listed);
        Ok(item)
    }
    async fn get_upload_url(&self, _: &str, _: u64) -> slack_api::Result<UploadSlot> {
        Ok(UploadSlot {
            upload_url: "https://files.example.test/upload".into(),
            file_id: "F1".into(),
        })
    }
    async fn upload_bytes<R: tokio::io::AsyncRead + Send + 'static>(
        &self,
        _: &UploadSlot,
        reader: R,
        length: u64,
        progress: impl Fn(u64) + Send + Sync + 'static,
    ) -> slack_api::Result<()> {
        use tokio::io::AsyncReadExt;
        let mut bytes = Vec::new();
        Box::pin(reader).read_to_end(&mut bytes).await.unwrap();
        progress(length);
        Ok(())
    }
    async fn complete_upload(
        &self,
        _: &[(String, String)],
        channel: Option<&str>,
        _: Option<&str>,
        initial_comment: Option<&str>,
    ) -> slack_api::Result<CompletedUpload> {
        self.s.completed.lock().unwrap().push((
            channel.unwrap_or_default().into(),
            initial_comment.map(Into::into),
        ));
        if self.s.complete_fail.load(Ordering::SeqCst) {
            return Err(refused());
        }
        Ok(CompletedUpload {
            files: vec![],
            message_ts: Some("1700000950.000000".into()),
        })
    }
    async fn users_prefs_get(
        &self,
        _: &[&str],
    ) -> slack_api::Result<serde_json::Map<String, serde_json::Value>> {
        self.s.prefs_calls.fetch_add(1, Ordering::SeqCst);
        self.s
            .prefs
            .lock()
            .unwrap()
            .clone()
            .ok_or(slack_api::Error::Unsupported)
    }
    async fn chat_share_message(
        &self,
        channel: &str,
        ts: &str,
        to: &str,
        text: &str,
    ) -> slack_api::Result<String> {
        self.s
            .shares
            .lock()
            .unwrap()
            .push((channel.into(), ts.into(), to.into(), text.into()));
        match *self.s.share_error.lock().unwrap() {
            Some(code) => Err(slack_api::Error::Slack { code: code.into() }),
            None => Ok("1700000800.000000".into()),
        }
    }
    async fn update_message(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn delete_message(&self, _: &str, _: &str) -> slack_api::Result<()> {
        let gate = self.s.delete_gates.lock().unwrap().pop_front();
        if let Some(gate) = gate
            && !gate.await.unwrap_or(false)
        {
            return Err(refused());
        }
        Ok(())
    }
    async fn mark(&self, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn add_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn remove_reaction(&self, _: &str, _: &str, _: &str) -> slack_api::Result<()> {
        Ok(())
    }
    async fn search(&self, _: &str, _: u32) -> slack_api::Result<slack_api::SearchPage> {
        Err(slack_api::Error::Unsupported)
    }
    async fn pins_add(&self, _: &str, ts: &str) -> slack_api::Result<()> {
        self.pin_write(true, ts).await
    }
    async fn pins_remove(&self, _: &str, ts: &str) -> slack_api::Result<()> {
        self.pin_write(false, ts).await
    }
    async fn pins_list(&self, _: &str) -> slack_api::Result<Vec<PinnedItem>> {
        self.s.pins_calls.fetch_add(1, Ordering::SeqCst);
        if self.s.list_hold.load(Ordering::SeqCst) {
            self.s.list_release.notified().await;
        }
        Ok(self.s.pins.lock().unwrap().clone())
    }
    async fn bookmarks_list(&self, _: &str) -> slack_api::Result<Vec<Bookmark>> {
        self.s.bookmark_calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.s.bookmarks.lock().unwrap().clone())
    }
    async fn bookmarks_add(
        &self,
        channel: &str,
        title: &str,
        link: &str,
        _: Option<&str>,
    ) -> slack_api::Result<Option<Bookmark>> {
        let n = {
            let mut writes = self.s.bookmark_writes.lock().unwrap();
            writes.push((channel.into(), title.into(), link.into()));
            writes.len()
        };
        if self.s.add_hold.load(Ordering::SeqCst) {
            self.s.add_release.notified().await;
        }
        if self.s.add_fail.load(Ordering::SeqCst) {
            return Err(refused());
        }
        let mut b = bookmark(&format!("Bk{}", 8 + n), title, "zz", None);
        b.link = Some(link.into());
        Ok(Some(b))
    }
    async fn chat_schedule_message(
        &self,
        channel: &str,
        post_at: i64,
        text: &str,
        thread_ts: Option<&str>,
    ) -> slack_api::Result<ScheduledMessage> {
        self.s
            .sched_threads
            .lock()
            .unwrap()
            .push(thread_ts.map(Into::into));
        let n = {
            let mut log = self.s.sched_log.lock().unwrap();
            log.push(format!("schedule {channel} {text}"));
            log.len()
        };
        if let Some(code) = *self.s.sched_error.lock().unwrap() {
            return Err(slack_api::Error::Slack { code: code.into() });
        }
        let item = ScheduledMessage {
            id: format!("Qnew{n}"),
            channel: channel.into(),
            post_at,
            text: text.into(),
            blocks: Vec::new(),
        };
        self.s.scheduled.lock().unwrap().push(item.clone());
        Ok(item)
    }
    async fn chat_scheduled_list(
        &self,
        cursor: Option<&str>,
    ) -> slack_api::Result<(Vec<ScheduledMessage>, Option<String>)> {
        self.s.sched_log.lock().unwrap().push("list".into());
        let all = self.s.scheduled.lock().unwrap().clone();
        let size = self.s.sched_page.load(Ordering::SeqCst);
        let from: usize = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        if size == 0 {
            return Ok((all, None));
        }
        let end = (from + size).min(all.len());
        let next = (end < all.len()).then(|| end.to_string());
        Ok((all[from..end].to_vec(), next))
    }
    async fn chat_delete_scheduled(&self, _: &str, id: &str) -> slack_api::Result<()> {
        let mut log = self.s.sched_log.lock().unwrap();
        log.push(format!("delete {id}"));
        if self.s.sched_delete_fail.load(Ordering::SeqCst) {
            return Err(refused());
        }
        self.s.scheduled.lock().unwrap().retain(|i| i.id != id);
        Ok(())
    }
    async fn usergroups_list(&self, _: bool) -> slack_api::Result<Vec<slack_api::UserGroup>> {
        Ok(self.s.groups.lock().unwrap().clone())
    }
    async fn edge_users_search(
        &self,
        scope: &str,
        query: &str,
        _: u32,
        channel: Option<&str>,
    ) -> slack_api::Result<Vec<User>> {
        self.s.edge_calls.lock().unwrap().push((
            scope.into(),
            query.into(),
            channel.map(Into::into),
        ));
        self.pressed().await?;
        self.s
            .edge_users
            .lock()
            .unwrap()
            .clone()
            .ok_or(slack_api::Error::Unsupported)
    }
    async fn me_message(&self, channel: &str, text: &str) -> slack_api::Result<String> {
        self.log(format!("me {channel} {text}"));
        Ok("1700000990.000000".into())
    }
    async fn set_presence(&self, away: bool) -> slack_api::Result<()> {
        self.log(format!("presence {}", if away { "away" } else { "auto" }));
        Ok(())
    }
    async fn dnd_set_snooze(&self, minutes: u32) -> slack_api::Result<slack_api::DndInfo> {
        self.log(format!("dnd {minutes}"));
        Ok(Default::default())
    }
    async fn dnd_end_snooze(&self) -> slack_api::Result<()> {
        self.log("dnd off".into());
        Ok(())
    }
    async fn prefs_set_notification(
        &self,
        name: &str,
        value: &str,
        target: &slack_api::NotifyTarget,
        sync: bool,
    ) -> slack_api::Result<()> {
        let slack_api::NotifyTarget::Channel(id) = target else {
            panic!("a global write");
        };
        self.log(format!("pref {name} {id} {value} sync={sync}"));
        Ok(())
    }
    async fn conversation_invite(&self, channel: &str, users: &[String]) -> slack_api::Result<()> {
        self.log(format!("invite {channel} {}", users.join(",")));
        Ok(())
    }
    async fn set_topic(&self, channel: &str, topic: &str) -> slack_api::Result<()> {
        self.log(format!("topic {channel} {topic}"));
        Ok(())
    }
    async fn users_profile_set_status(
        &self,
        text: &str,
        emoji: &str,
        expiration: i64,
    ) -> slack_api::Result<()> {
        self.s
            .status_calls
            .lock()
            .unwrap()
            .push((text.into(), emoji.into(), expiration));
        if self.s.status_fail.load(Ordering::SeqCst) {
            return Err(slack_api::Error::Slack {
                code: "internal_error".into(),
            });
        }
        Ok(())
    }
    async fn bot_info(&self, _: &str) -> slack_api::Result<slack_api::Bot> {
        if self.s.bot_hangs.load(Ordering::SeqCst) {
            std::future::pending::<()>().await;
        }
        Ok(slack_api::Bot {
            name: Some("giphy".into()),
            app_id: Some("A1".into()),
            image: Some("https://media.example/icon.png".into()),
        })
    }
    async fn block_action(&self, press: &slack_api::BlockAction) -> slack_api::Result<()> {
        self.s.presses.lock().unwrap().push(press.clone());
        self.pressed().await
    }
    async fn attachment_action(
        &self,
        press: &slack_api::AttachmentAction,
    ) -> slack_api::Result<()> {
        self.s.legacy_presses.lock().unwrap().push(press.clone());
        self.pressed().await
    }
    async fn block_suggestions(
        &self,
        s: &slack_api::BlockSuggestions,
    ) -> slack_api::Result<Vec<slack_api::OptionGroup>> {
        self.suggest(&s.query.0).await
    }
    async fn attachment_suggestions(
        &self,
        s: &slack_api::AttachmentSuggestions,
    ) -> slack_api::Result<Vec<slack_api::OptionGroup>> {
        let payload: serde_json::Value = serde_json::from_str(&s.payload.0).unwrap();
        self.suggest(payload["value"].as_str().unwrap()).await
    }
    async fn conversations_list(
        &self,
        _: Option<&str>,
        _: u32,
    ) -> slack_api::Result<slack_api::ChannelsPage> {
        let channels = self.s.browse.lock().unwrap().clone();
        if channels.is_empty() {
            return Err(slack_api::Error::Unsupported);
        }
        Ok(slack_api::ChannelsPage {
            channels,
            next_cursor: None,
        })
    }
    fn app_actions(&self) -> bool {
        self.s.app_actions.load(Ordering::SeqCst)
    }
    async fn view_get(&self, id: &str) -> slack_api::Result<View> {
        self.s.views.get(id).await
    }
    async fn view_submit(&self, s: &ViewSubmit) -> slack_api::Result<SubmitReply> {
        self.s.views.submit(s).await
    }
    async fn view_close(&self, c: &ViewClose) -> slack_api::Result<()> {
        self.s.views.closed.lock().unwrap().push(c.clone());
        Ok(())
    }
    async fn chat_command(
        &self,
        channel: &str,
        command: &str,
        disp: &str,
        args: Option<&[RichTextBlock]>,
        thread_ts: Option<&str>,
        client_token: &str,
    ) -> slack_api::Result<slack_api::CommandReply> {
        self.s.command_calls.lock().unwrap().push(CommandCall {
            channel: channel.into(),
            command: command.into(),
            disp: disp.into(),
            args: args.map(<[_]>::to_vec),
            thread_ts: thread_ts.map(Into::into),
            client_token: client_token.into(),
        });
        if let Some(code) = *self.s.command_error.lock().unwrap() {
            return Err(slack_api::Error::Slack { code: code.into() });
        }
        Ok(slack_api::CommandReply {
            response: self.s.command_response.lock().unwrap().clone(),
        })
    }
    async fn app_commands(&self) -> slack_api::Result<Vec<SlashCommand>> {
        self.s
            .commands
            .lock()
            .unwrap()
            .clone()
            .ok_or(slack_api::Error::Unsupported)
    }
    fn realtime(&self, _: &str) -> Option<Realtime> {
        self.realtime.lock().unwrap().take()
    }
}

impl Fake {
    fn log(&self, call: String) {
        self.s.calls.lock().unwrap().push(call);
    }

    async fn suggest(&self, query: &str) -> slack_api::Result<Vec<slack_api::OptionGroup>> {
        self.s.suggest_calls.lock().unwrap().push(query.into());
        let gate = self.s.suggest_gates.lock().unwrap().pop_front();
        if let Some(gate) = gate
            && gate.await == Ok(false)
        {
            return Err(refused());
        }
        self.pressed().await?;
        Ok(suggested(query))
    }

    async fn pressed(&self) -> slack_api::Result<()> {
        drop(self.s.press_gate.lock().await);
        match *self.s.press_error.lock().unwrap() {
            Some("invalid_auth") => Err(slack_api::Error::InvalidAuth),
            Some("stalled") => Err(slack_api::Error::Stalled),
            Some(code) => Err(slack_api::Error::Slack { code: code.into() }),
            None => Ok(()),
        }
    }

    async fn pin_write(&self, pinned: bool, ts: &str) -> slack_api::Result<()> {
        self.s.pin_writes.lock().unwrap().push((pinned, ts.into()));
        if self.s.pin_hold.load(Ordering::SeqCst) {
            self.s.pin_release.notified().await;
        }
        if self.s.pin_fail.load(Ordering::SeqCst) {
            return Err(refused());
        }
        Ok(())
    }
}
