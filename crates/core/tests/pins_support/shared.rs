//! What the test sets on the fake and reads back from it.

use super::*;
use std::collections::VecDeque;
use tokio::sync::oneshot;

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
    /// Pins and added reactions wait for `pin_release` while set.
    pub pin_hold: AtomicBool,
    pub pin_release: Notify,
    pub pin_fail: AtomicBool,
    /// Slack takes the pin (`pins` says so) but its answer is lost.
    pub pin_lost: AtomicBool,
    pub bookmarks: Mutex<Vec<Bookmark>>,
    pub bookmark_calls: AtomicUsize,
    /// (channel, title, link) of each `bookmarks.add`.
    pub bookmark_writes: Mutex<Vec<(String, String, String)>>,
    /// The other bookmark writes in order, as words: `edit Bk1 Docs`, `remove Bk1`,
    /// `folder Specs`, `order Bk2,Bk1`. One Slack takes changes `bookmarks`.
    pub bookmark_log: Mutex<Vec<String>>,
    /// One per coming write of `bookmark_log`: it waits for its verdict, a code refuses it.
    pub bookmark_gates: Mutex<VecDeque<oneshot::Receiver<Result<(), &'static str>>>>,
    /// One per coming `bookmarks.list`: it waits with the list it read.
    pub bookmark_list_gates: Mutex<VecDeque<oneshot::Receiver<()>>>,
    /// Bookmarks take another order.
    pub bookmark_order: AtomicBool,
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
    /// Posts of blocks go through, the answer without a ts.
    pub post_unnamed: AtomicBool,
    /// The error code of a post that fails; "internal_error" without one.
    pub post_error: Mutex<Option<&'static str>>,
    /// History and threads answer with a 5xx.
    pub history_down: AtomicBool,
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
    /// Slack's clock against this computer's, in seconds.
    pub clock: std::sync::atomic::AtomicI64,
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
    /// The code an edit, delete, reaction, topic, invite or global pref write is refused with.
    pub write_code: Mutex<Option<&'static str>>,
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
    /// While set, a `me_message` waits for `me_release` and is then refused.
    pub me_hold: std::sync::atomic::AtomicBool,
    pub me_release: Notify,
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
