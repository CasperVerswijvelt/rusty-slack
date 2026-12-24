//! Where data comes from: a signed-in session or generated demo data.

use crate::realtime::Realtime;
use slack_api::{
    ActivityEntry, ActivityPage, AttachmentAction, AttachmentSuggestions, AuthTest, BlockAction,
    BlockSuggestions, Bookmark, ChannelInfo, ChannelsPage, CommandReply, CompletedUpload,
    ConversationInfo, Counts, DndInfo, EdgeFilter, EmojiList, FilePage, FilesPage, FilesShare, Gif,
    HistoryPage, Media, MediaError, Message, NotifyTarget, OptionGroup, OwnPresence, PeoplePage,
    PinnedItem, PostedMessage, Result, RichTextBlock, SavedFilter, SavedItem, SavedPage,
    SavedUpdate, ScheduledMessage, SearchPage, SearchSort, SectionsPage, SlashCommand, StarsPage,
    ThreadsView, UploadSlot, User, UserBoot, UserGroup,
};
use slack_auth::StoredSession;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use tokio::io::AsyncRead;
use url::Url;

/// The Slack calls sync needs. Implemented for [`slack_api::Client`];
/// tests implement it with a fake. Implementors may write `async fn`.
pub trait SlackSource: PeopleSource {
    fn auth_test(&self) -> impl Future<Output = Result<AuthTest>> + Send;
    fn user_boot(&self) -> impl Future<Output = Result<UserBoot>> + Send;
    fn counts(&self) -> impl Future<Output = Result<Counts>> + Send;
    fn conversation_history(
        &self,
        channel: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> impl Future<Output = Result<HistoryPage>> + Send;
    fn user_info(&self, user: &str) -> impl Future<Output = Result<User>> + Send;
    /// Up to `limit` messages between `oldest` and `latest` (either open), newest first;
    /// `inclusive` keeps messages at exactly a bound. With `latest` the page ends there and
    /// `has_more` means older remain; with only `oldest` it starts there and `has_more` means
    /// newer remain (as Slack's "retrieving individual messages" guide relies on).
    fn history_range(
        &self,
        channel: &str,
        oldest: Option<&str>,
        latest: Option<&str>,
        inclusive: bool,
        limit: u32,
    ) -> impl Future<Output = Result<HistoryPage>> + Send;
    /// A page of a thread: the parent first, then replies oldest first within the page. The
    /// first page holds the newest `limit` replies; the cursor pages older, the parent repeated.
    fn replies(
        &self,
        channel: &str,
        ts: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> impl Future<Output = Result<HistoryPage>> + Send;
    /// `chat.postMessage` with escaped plain `text`; returns the posted message.
    fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        reply_broadcast: bool,
    ) -> impl Future<Output = Result<Message>> + Send;
    fn update_message(
        &self,
        channel: &str,
        ts: &str,
        text: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    fn delete_message(&self, channel: &str, ts: &str) -> impl Future<Output = Result<()>> + Send;
    /// Moves the read cursor of `channel` to `ts`.
    fn mark(&self, channel: &str, ts: &str) -> impl Future<Output = Result<()>> + Send;
    fn add_reaction(
        &self,
        channel: &str,
        ts: &str,
        name: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    fn remove_reaction(
        &self,
        channel: &str,
        ts: &str,
        name: &str,
    ) -> impl Future<Output = Result<()>> + Send;
    /// Page `page` (from 1) of the messages matching `api_query` ([`crate::api_query`]),
    /// [`crate::search_state::SEARCH_PAGE`] per page, matched terms between U+E000 and U+E001.
    fn search(&self, api_query: &str, page: u32)
    -> impl Future<Output = Result<SearchPage>> + Send;
    /// [`SlackSource::search`] in order `sort`. A source without it only has the relevant one.
    fn search_sorted(
        &self,
        api_query: &str,
        page: u32,
        sort: SearchSort,
    ) -> impl Future<Output = Result<SearchPage>> + Send {
        async move {
            match sort {
                SearchSort::Relevant => self.search(api_query, page).await,
                _ => Err(slack_api::Error::Unsupported),
            }
        }
    }
    /// The files matching `query` in date order, as [`SlackSource::search_files`] pages them;
    /// that one serves [`SearchSort::Relevant`].
    fn search_files_sorted(
        &self,
        _query: &str,
        _page: u32,
        _sort: SearchSort,
    ) -> impl Future<Output = Result<FilePage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Page `page` (from 1) of the files matching `query`, which takes the message modifiers.
    /// The results do not say where a file was shared.
    fn search_files(
        &self,
        _query: &str,
        _page: u32,
    ) -> impl Future<Output = Result<FilePage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// The people matching `query` (plain words), bots included, deleted people not. Only page
    /// 1 has any. `scope_id` is [`UserBoot::edge_scope_id`].
    fn search_people(
        &self,
        _scope_id: &str,
        _query: &str,
        _page: u32,
    ) -> impl Future<Output = Result<PeoplePage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// An image or file, at most `max_bytes` long. The default has none.
    fn get_media(
        &self,
        _url: &str,
        _max_bytes: usize,
    ) -> impl Future<Output = std::result::Result<Media, MediaError>> + Send {
        async { Err(MediaError::NotAllowed) }
    }
    /// Streams a file into `dest`, at most `max_bytes` long, and returns its content type. A
    /// web page is refused unless `allow_html`. The default buffers through [`Self::get_media`].
    /// On `Err` the source leaves no file at `dest`.
    fn download_media(
        &self,
        url: &str,
        max_bytes: usize,
        allow_html: bool,
        dest: &Path,
    ) -> impl Future<Output = std::result::Result<Option<String>, MediaError>> + Send {
        let media = self.get_media(url, max_bytes);
        let dest = dest.to_path_buf();
        async move {
            let m = media.await?;
            if !allow_html && slack_api::is_html(m.content_type.as_deref()) {
                return Err(MediaError::Html);
            }
            let bytes = m.bytes;
            tokio::task::spawn_blocking(move || {
                std::fs::write(&dest, bytes).inspect_err(|_| {
                    // A partial write must not leave `dest` behind.
                    let _ = std::fs::remove_file(&dest);
                })
            })
            .await
            .map_err(|_| MediaError::Io(std::io::ErrorKind::Other))?
            .map_err(|e| MediaError::Io(e.kind()))?;
            Ok(m.content_type)
        }
    }
    /// The team's custom emoji. The default has none.
    fn emoji_list(&self) -> impl Future<Output = Result<EmojiList>> + Send {
        async { Ok(EmojiList::default()) }
    }
    /// One page of the sidebar sections (`users.channelSections.list`), after `cursor`. The
    /// default has none: the sidebar uses its fallback sections.
    fn channel_sections(
        &self,
        _cursor: Option<&str>,
    ) -> impl Future<Output = Result<SectionsPage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `stars.add` (`true`) or `stars.remove` for a conversation.
    fn set_star(&self, _channel: &str, _starred: bool) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// One page of the starred conversations (`stars.list`), from page 1.
    fn starred_page(&self, _page: u32) -> impl Future<Output = Result<StarsPage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.channelSections.create`; returns the new section's id.
    fn create_section(&self, _name: &str) -> impl Future<Output = Result<String>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.channelSections.set`: `emoji` is the section's current one, sent back.
    fn rename_section(
        &self,
        _id: &str,
        _name: &str,
        _emoji: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    fn delete_section(&self, _id: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.channelSections.channels.bulkUpdate`: (section id, channel ids) to insert into
    /// and to remove from, in one call.
    fn move_channels(
        &self,
        _insert: &[(String, Vec<String>)],
        _remove: &[(String, Vec<String>)],
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.prefs.set`.
    fn prefs_set(&self, _name: &str, _value: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `subscriptions.thread.getView`: a page of followed threads; the next page passes the
    /// `latest_reply` of the last thread of the page before as `current_ts`.
    fn threads_view(
        &self,
        _current_ts: Option<&str>,
        _limit: u32,
    ) -> impl Future<Output = Result<ThreadsView>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `subscriptions.thread.mark`: thread `thread_ts` read up to `ts`, or unread from it.
    fn thread_mark(
        &self,
        _channel: &str,
        _thread_ts: &str,
        _ts: &str,
        _read: bool,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `activity.feed`: a page of the Activity feed, newest first; `types` are wire item
    /// types such as `at_user` or `thread_v2`.
    fn activity_feed(
        &self,
        _types: &[&str],
        _cursor: Option<&str>,
        _limit: u32,
    ) -> impl Future<Output = Result<ActivityPage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `activity.markRead`, or `activity.markUnread` when `read` is false.
    fn activity_mark(
        &self,
        _entries: &[ActivityEntry],
        _read: bool,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `messages.list`: the messages at the given (channel, timestamps), by channel.
    fn messages_list(
        &self,
        _ids: &[(String, Vec<String>)],
    ) -> impl Future<Output = Result<HashMap<String, Vec<Message>>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `saved.list`: one page of the items of `filter`, after `cursor`.
    fn saved_list(
        &self,
        _filter: SavedFilter,
        _cursor: Option<&str>,
    ) -> impl Future<Output = Result<SavedPage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `saved.add`, with a reminder time (unix seconds).
    fn saved_add(
        &self,
        _channel: &str,
        _ts: &str,
        _due: Option<i64>,
    ) -> impl Future<Output = Result<SavedItem>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    fn saved_update(
        &self,
        _channel: &str,
        _ts: &str,
        _update: SavedUpdate,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    fn saved_delete(&self, _channel: &str, _ts: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `files.list`: page `page` (from 1) of `count` files, newest first.
    fn files_list(
        &self,
        _page: u32,
        _count: u32,
    ) -> impl Future<Output = Result<FilesPage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.list`: one page of the team's public, not archived channels.
    fn conversations_list(
        &self,
        _cursor: Option<&str>,
        _limit: u32,
    ) -> impl Future<Output = Result<ChannelsPage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.join`; the joined channel.
    fn join(&self, _channel: &str) -> impl Future<Output = Result<ChannelInfo>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.leave`; not being in the channel is no error.
    fn leave(&self, _channel: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.close` of a DM or group DM; already closed is no error.
    fn conversations_close(&self, _channel: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.create`; the new channel.
    fn create_channel(
        &self,
        _name: &str,
        _private: bool,
    ) -> impl Future<Output = Result<ChannelInfo>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.open`: the DM or group DM with `users`, opened if needed; its id.
    fn open_conversation(&self, _users: &[String]) -> impl Future<Output = Result<String>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.open` of a closed DM or group DM by its id.
    fn resume_conversation(&self, _channel: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `files.getUploadURLExternal`: where to POST a file of `length` bytes.
    fn get_upload_url(
        &self,
        _filename: &str,
        _length: u64,
    ) -> impl Future<Output = Result<UploadSlot>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// POSTs `length` bytes from `reader` to the slot; `progress` gets the bytes sent so far,
    /// increasing, ending at `length` on success.
    fn upload_bytes<R: AsyncRead + Send + 'static>(
        &self,
        _slot: &UploadSlot,
        _reader: R,
        _length: u64,
        _progress: impl Fn(u64) + Send + Sync + 'static,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `files.completeUploadExternal`: the uploaded `(id, title)` pairs as one message in
    /// `channel`, a reply when `thread_ts`, with `initial_comment` as its text. Without
    /// `channel` the files stay private until [`SlackSource::share_files`].
    fn complete_upload(
        &self,
        _files: &[(String, String)],
        _channel: Option<&str>,
        _thread_ts: Option<&str>,
        _initial_comment: Option<&str>,
    ) -> impl Future<Output = Result<CompletedUpload>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `files.share` (web-only): completed files as one message; its ts, empty when unknown.
    fn share_files(&self, _args: FilesShare) -> impl Future<Output = Result<String>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `files.delete`: a file completed without a channel that will never be shared.
    fn delete_file(&self, _file_id: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.profile.set`: the status text, emoji (`:name:`) and expiration (unix seconds,
    /// 0 never); empty text and emoji clear it.
    fn users_profile_set_status(
        &self,
        _text: &str,
        _emoji: &str,
        _expiration: i64,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.prefs.get` (web-only) for the named prefs, values as Slack sent them.
    fn users_prefs_get(
        &self,
        _names: &[&str],
    ) -> impl Future<Output = Result<serde_json::Map<String, serde_json::Value>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `pins.add`; already pinned is ok.
    fn pins_add(&self, _channel: &str, _ts: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `pins.remove`; not pinned is ok.
    fn pins_remove(&self, _channel: &str, _ts: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `pins.list`: the pinned messages, newest first.
    fn pins_list(&self, _channel: &str) -> impl Future<Output = Result<Vec<PinnedItem>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `bookmarks.list`, in rank order.
    fn bookmarks_list(&self, _channel: &str) -> impl Future<Output = Result<Vec<Bookmark>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `bookmarks.add` of a link; the new bookmark when Slack returns it.
    fn bookmarks_add(
        &self,
        _channel: &str,
        _title: &str,
        _link: &str,
        _emoji: Option<&str>,
    ) -> impl Future<Output = Result<Option<Bookmark>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.shareMessage` (web-only): forwards message `ts` of `channel` to `share_channel`
    /// with a note; the new message's ts.
    fn chat_share_message(
        &self,
        _channel: &str,
        _ts: &str,
        _share_channel: &str,
        _text: &str,
    ) -> impl Future<Output = Result<String>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.deleteAttachment` (web-only): hides attachment `attachment_id` of an own message.
    fn chat_delete_attachment(
        &self,
        _channel: &str,
        _ts: &str,
        _attachment_id: i64,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.scheduleMessage` at `post_at` (unix seconds).
    fn chat_schedule_message(
        &self,
        _channel: &str,
        _post_at: i64,
        _text: &str,
        _thread_ts: Option<&str>,
    ) -> impl Future<Output = Result<ScheduledMessage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// One page of `chat.scheduledMessages.list` and the next page's cursor.
    fn chat_scheduled_list(
        &self,
        _cursor: Option<&str>,
    ) -> impl Future<Output = Result<(Vec<ScheduledMessage>, Option<String>)>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.deleteScheduledMessage`.
    fn chat_delete_scheduled(
        &self,
        _channel: &str,
        _id: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.postMessage` of `rich_text` blocks with `client_msg_id` and no text.
    fn post_blocks(
        &self,
        _channel: &str,
        _blocks: &[RichTextBlock],
        _client_msg_id: &str,
        _thread_ts: Option<&str>,
        _broadcast: bool,
    ) -> impl Future<Output = Result<PostedMessage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// The GIF picker's results for `query`, the featured ones when it is empty.
    fn gifs(&self, _query: &str) -> impl Future<Output = Result<Vec<Gif>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Whether the workspace `team` has the GIF picker on; on Enterprise `grid` its org decides.
    fn gif_picker_allowed(
        &self,
        _team: &str,
        _grid: bool,
    ) -> impl Future<Output = Result<bool>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// [`SlackSource::post_blocks`] with GIFs from the picker; `blocks` may be empty.
    fn post_gifs(
        &self,
        _channel: &str,
        _blocks: &[RichTextBlock],
        _gifs: &[Gif],
        _client_msg_id: &str,
        _thread_ts: Option<&str>,
        _broadcast: bool,
    ) -> impl Future<Output = Result<PostedMessage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.update` with new blocks.
    fn update_blocks(
        &self,
        _channel: &str,
        _ts: &str,
        _blocks: &[RichTextBlock],
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.scheduleMessage` of blocks at `post_at` (unix seconds).
    fn schedule_blocks(
        &self,
        _channel: &str,
        _post_at: i64,
        _blocks: &[RichTextBlock],
        _thread_ts: Option<&str>,
    ) -> impl Future<Output = Result<ScheduledMessage>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.info` with the member count.
    fn conversation_info(
        &self,
        _channel: &str,
    ) -> impl Future<Output = Result<ConversationInfo>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// One page of `conversations.members` and the next cursor.
    fn conversation_members(
        &self,
        _channel: &str,
        _cursor: Option<&str>,
    ) -> impl Future<Output = Result<(Vec<String>, Option<String>)>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.invite`.
    fn conversation_invite(
        &self,
        _channel: &str,
        _users: &[String],
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.kick`.
    fn conversation_kick(
        &self,
        _channel: &str,
        _user: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.rename`; the name Slack stored.
    fn conversation_rename(
        &self,
        _channel: &str,
        _name: &str,
    ) -> impl Future<Output = Result<String>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.setTopic`.
    fn set_topic(&self, _channel: &str, _topic: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.setPurpose`.
    fn set_purpose(
        &self,
        _channel: &str,
        _purpose: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `conversations.archive`.
    fn archive(&self, _channel: &str) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `permissions.info` (web-only): the allowed names among `names`.
    fn permissions_info(
        &self,
        _user: &str,
        _channel: Option<&str>,
        _names: &[&str],
    ) -> impl Future<Output = Result<Vec<String>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.setPresence`: away, or auto.
    fn set_presence(&self, _away: bool) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.getPresence` of the caller.
    fn users_get_presence(&self) -> impl Future<Output = Result<OwnPresence>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `dnd.info` of the caller.
    fn dnd_info(&self) -> impl Future<Output = Result<DndInfo>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `dnd.setSnooze` for a number of minutes.
    fn dnd_set_snooze(&self, _minutes: u32) -> impl Future<Output = Result<DndInfo>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `dnd.endSnooze`.
    fn dnd_end_snooze(&self) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.prefs.set` with several prefs.
    fn prefs_set_many(
        &self,
        _prefs: &serde_json::Map<String, serde_json::Value>,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `users.prefs.setNotifications` (web-only).
    fn prefs_set_notification(
        &self,
        _name: &str,
        _value: &str,
        _target: &NotifyTarget,
        _sync: bool,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.meMessage`; the new message's ts.
    fn me_message(
        &self,
        _channel: &str,
        _text: &str,
    ) -> impl Future<Output = Result<String>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.command` (web-only): arguments as blocks, none when blank.
    fn chat_command(
        &self,
        _channel: &str,
        _command: &str,
        _disp: &str,
        _args: Option<&[RichTextBlock]>,
        _thread_ts: Option<&str>,
        _client_token: &str,
    ) -> impl Future<Output = Result<CommandReply>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `bots.info`.
    fn bot_info(&self, _bot: &str) -> impl Future<Output = Result<slack_api::Bot>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Whether the controls of app messages can be used.
    fn app_actions(&self) -> bool {
        crate::sync::APP_ACTIONS_AVAILABLE
    }
    /// `blocks.actions` (web-only): a use of a control, sent once.
    fn block_action(&self, _action: &BlockAction) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `blocks.suggestions` (web-only): an external menu's options.
    fn block_suggestions(
        &self,
        _search: &BlockSuggestions,
    ) -> impl Future<Output = Result<Vec<OptionGroup>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.attachmentAction` (web-only): a use of a legacy control, sent once.
    fn attachment_action(
        &self,
        _action: &AttachmentAction,
    ) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `chat.attachmentSuggestion` (web-only): a legacy external menu's options.
    fn attachment_suggestions(
        &self,
        _search: &AttachmentSuggestions,
    ) -> impl Future<Output = Result<Vec<OptionGroup>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `views.get` (web-only): an app dialog.
    fn view_get(&self, _id: &str) -> impl Future<Output = Result<slack_api::View>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `views.submit` (web-only), sent once.
    fn view_submit(
        &self,
        _submit: &slack_api::ViewSubmit,
    ) -> impl Future<Output = Result<slack_api::SubmitReply>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `views.close` (web-only), sent once.
    fn view_close(&self, _close: &slack_api::ViewClose) -> impl Future<Output = Result<()>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// The slash command list (`client.appCommands`, else `commands.list`), by name.
    fn app_commands(&self) -> impl Future<Output = Result<Vec<SlashCommand>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// `usergroups.list` of enabled groups, with members when `include_users`.
    fn usergroups_list(
        &self,
        _include_users: bool,
    ) -> impl Future<Output = Result<Vec<UserGroup>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Edge `users/search` (web-only) in `scope_id` ([`UserBoot::edge_scope_id`]).
    fn edge_users_search(
        &self,
        _scope_id: &str,
        _query: &str,
        _count: u32,
        _channel: Option<&str>,
    ) -> impl Future<Output = Result<Vec<User>>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Edge `users/list` (web-only, channel-scoped): a page of a channel's members or apps
    /// after `marker`, and the next marker.
    fn edge_channel_users(
        &self,
        _scope_id: &str,
        _channel: &str,
        _filter: EdgeFilter,
        _marker: Option<&str>,
    ) -> impl Future<Output = Result<(Vec<User>, Option<String>)>> + Send {
        async { Err(slack_api::Error::Unsupported) }
    }
    /// Sends later calls to `api_base` (`<team url>/api/`). Sync passes only
    /// a checked Slack https url. The default ignores it.
    fn set_api_base(&self, _api_base: Url) {}
    /// Live events of team `team_id`, started on the current tokio runtime. Core asks once,
    /// once the team is known. The default has none (demo, plain clients).
    fn realtime(&self, _team_id: &str) -> Option<Realtime> {
        None
    }
    /// Demo only: simulated events run (D23).
    fn demo_live(&self) -> bool {
        false
    }
    /// Demo only: some ids open a dialog of an invented app (`demo/dialogs.rs`).
    fn demo_dialogs(&self) -> bool {
        false
    }
    /// Demo only: the gap between simulated events. The default is the main demo profile's.
    fn demo_tick_every(&self) -> std::time::Duration {
        crate::demo::MAIN.tick
    }
    /// Demo only: emits the next simulated event, `open` being the open conversation.
    fn demo_tick(&self, _open: Option<&str>) {}
    /// Demo only: the link drops, `count` messages reach `open` meanwhile, and it is back.
    fn demo_miss(&self, _open: Option<&str>, _count: usize) {}
    /// Demo only, live: shortly before [`SlackSource::demo_tick`], the author of a coming
    /// message in `open` starts typing.
    fn demo_typing(&self, _open: Option<&str>) {}
}

mod client;
mod people;
mod session;

pub use people::PeopleSource;

pub(crate) use session::SessionClient;

/// `<team url>/api/` when `team_url` is plain https on slack.com or a
/// subdomain of it; `None` otherwise.
pub(crate) fn api_base(team_url: &Url) -> Option<Url> {
    let host = team_url.host_str()?;
    let slack = host == "slack.com" || host.ends_with(".slack.com");
    let plain = team_url.username().is_empty()
        && team_url.password().is_none()
        && team_url.port().is_none();
    if team_url.scheme() != "https" || !slack || !plain {
        return None;
    }
    let mut api = team_url.clone();
    api.set_path("/api/");
    api.set_query(None);
    api.set_fragment(None);
    Some(api)
}

/// What [`crate::Core::start`] runs on.
pub enum Source {
    Session(StoredSession),
    /// Generated data: no account, no network, no cache file. `live`: simulated events (D23).
    Demo {
        live: bool,
        workspace: DemoWorkspace,
    },
}

/// Which generated workspace [`Source::Demo`] runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DemoWorkspace {
    /// "Demo workspace": the snaps and the scroll bench run on it.
    Main,
    /// "Northwind Labs": smaller, with slower simulated events.
    Second,
}
