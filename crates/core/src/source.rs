//! Where data comes from: a signed-in session or generated demo data.

use crate::realtime::Realtime;
use crate::search_state::SEARCH_PAGE;
use slack_api::{
    ActivityEntry, ActivityPage, AuthTest, ChannelInfo, ChannelsPage, Client, Counts, EmojiList,
    FilesPage, HistoryPage, Media, MediaError, Message, Result, SavedItem, SavedPage, SavedUpdate,
    SearchPage, SectionsPage, ThreadsView, User, UserBoot,
};
use slack_auth::StoredSession;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::RwLock;
use url::Url;

/// The Slack calls sync needs. Implemented for [`slack_api::Client`];
/// tests implement it with a fake. Implementors may write `async fn`.
pub trait SlackSource: Send + Sync {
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
    /// A page of a thread: the parent first, then replies oldest first.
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
    /// `saved.list`: one page of saved items, after `cursor`.
    fn saved_list(&self, _cursor: Option<&str>) -> impl Future<Output = Result<SavedPage>> + Send {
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
    /// Demo only: the gap between simulated events. The default is the main demo profile's.
    fn demo_tick_every(&self) -> std::time::Duration {
        crate::demo::MAIN.tick
    }
    /// Demo only: emits the next simulated event, `open` being the open conversation.
    fn demo_tick(&self, _open: Option<&str>) {}
    /// Demo only, live: shortly before [`SlackSource::demo_tick`], the author of a coming
    /// message in `open` starts typing.
    fn demo_typing(&self, _open: Option<&str>) {}
}

impl SlackSource for Client {
    fn auth_test(&self) -> impl Future<Output = Result<AuthTest>> + Send {
        Client::auth_test(self)
    }
    fn user_boot(&self) -> impl Future<Output = Result<UserBoot>> + Send {
        Client::user_boot(self)
    }
    fn counts(&self) -> impl Future<Output = Result<Counts>> + Send {
        Client::counts(self)
    }
    fn conversation_history(
        &self,
        channel: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> impl Future<Output = Result<HistoryPage>> + Send {
        Client::conversation_history(self, channel, limit, cursor)
    }
    fn user_info(&self, user: &str) -> impl Future<Output = Result<User>> + Send {
        Client::user_info(self, user)
    }
    fn history_range(
        &self,
        channel: &str,
        oldest: Option<&str>,
        latest: Option<&str>,
        inclusive: bool,
        limit: u32,
    ) -> impl Future<Output = Result<HistoryPage>> + Send {
        Client::history_range(self, channel, oldest, latest, inclusive, limit)
    }
    fn replies(
        &self,
        channel: &str,
        ts: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> impl Future<Output = Result<HistoryPage>> + Send {
        Client::replies(self, channel, ts, limit, cursor)
    }
    fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        reply_broadcast: bool,
    ) -> impl Future<Output = Result<Message>> + Send {
        Client::post_message(self, channel, text, thread_ts, reply_broadcast)
    }
    fn update_message(
        &self,
        channel: &str,
        ts: &str,
        text: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::update_message(self, channel, ts, text)
    }
    fn delete_message(&self, channel: &str, ts: &str) -> impl Future<Output = Result<()>> + Send {
        Client::delete_message(self, channel, ts)
    }
    fn mark(&self, channel: &str, ts: &str) -> impl Future<Output = Result<()>> + Send {
        Client::mark(self, channel, ts)
    }
    fn add_reaction(
        &self,
        channel: &str,
        ts: &str,
        name: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::add_reaction(self, channel, ts, name)
    }
    fn remove_reaction(
        &self,
        channel: &str,
        ts: &str,
        name: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::remove_reaction(self, channel, ts, name)
    }
    fn search(
        &self,
        api_query: &str,
        page: u32,
    ) -> impl Future<Output = Result<SearchPage>> + Send {
        Client::search_messages(self, api_query, page, SEARCH_PAGE)
    }
    fn get_media(
        &self,
        url: &str,
        max_bytes: usize,
    ) -> impl Future<Output = std::result::Result<Media, MediaError>> + Send {
        Client::get_media(self, url, max_bytes)
    }
    fn download_media(
        &self,
        url: &str,
        max_bytes: usize,
        allow_html: bool,
        dest: &Path,
    ) -> impl Future<Output = std::result::Result<Option<String>, MediaError>> + Send {
        Client::download_media(self, url, max_bytes, allow_html, dest)
    }
    fn emoji_list(&self) -> impl Future<Output = Result<EmojiList>> + Send {
        Client::emoji_list(self)
    }
    fn channel_sections(
        &self,
        cursor: Option<&str>,
    ) -> impl Future<Output = Result<SectionsPage>> + Send {
        Client::channel_sections(self, cursor)
    }
    fn create_section(&self, name: &str) -> impl Future<Output = Result<String>> + Send {
        Client::create_section(self, name)
    }
    fn rename_section(
        &self,
        id: &str,
        name: &str,
        emoji: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::rename_section(self, id, name, emoji)
    }
    fn delete_section(&self, id: &str) -> impl Future<Output = Result<()>> + Send {
        Client::delete_section(self, id)
    }
    fn move_channels(
        &self,
        insert: &[(String, Vec<String>)],
        remove: &[(String, Vec<String>)],
    ) -> impl Future<Output = Result<()>> + Send {
        Client::move_channels(self, insert, remove)
    }
    fn prefs_set(&self, name: &str, value: &str) -> impl Future<Output = Result<()>> + Send {
        Client::prefs_set(self, name, value)
    }
    fn threads_view(
        &self,
        current_ts: Option<&str>,
        limit: u32,
    ) -> impl Future<Output = Result<ThreadsView>> + Send {
        Client::threads_view(self, current_ts, limit)
    }
    fn thread_mark(
        &self,
        channel: &str,
        thread_ts: &str,
        ts: &str,
        read: bool,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::thread_mark(self, channel, thread_ts, ts, read)
    }
    fn activity_feed(
        &self,
        types: &[&str],
        cursor: Option<&str>,
        limit: u32,
    ) -> impl Future<Output = Result<ActivityPage>> + Send {
        Client::activity_feed(self, types, cursor, limit)
    }
    fn activity_mark(
        &self,
        entries: &[ActivityEntry],
        read: bool,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::activity_mark(self, entries, read)
    }
    fn messages_list(
        &self,
        ids: &[(String, Vec<String>)],
    ) -> impl Future<Output = Result<HashMap<String, Vec<Message>>>> + Send {
        Client::messages_list(self, ids)
    }
    fn saved_list(&self, cursor: Option<&str>) -> impl Future<Output = Result<SavedPage>> + Send {
        Client::saved_list(self, cursor)
    }
    fn saved_add(
        &self,
        channel: &str,
        ts: &str,
        due: Option<i64>,
    ) -> impl Future<Output = Result<SavedItem>> + Send {
        Client::saved_add(self, channel, ts, due)
    }
    fn saved_update(
        &self,
        channel: &str,
        ts: &str,
        update: SavedUpdate,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::saved_update(self, channel, ts, update)
    }
    fn saved_delete(&self, channel: &str, ts: &str) -> impl Future<Output = Result<()>> + Send {
        Client::saved_delete(self, channel, ts)
    }
    fn files_list(&self, page: u32, count: u32) -> impl Future<Output = Result<FilesPage>> + Send {
        Client::files_list(self, page, count)
    }
    fn conversations_list(
        &self,
        cursor: Option<&str>,
        limit: u32,
    ) -> impl Future<Output = Result<ChannelsPage>> + Send {
        Client::conversations_list(self, cursor, limit)
    }
    fn join(&self, channel: &str) -> impl Future<Output = Result<ChannelInfo>> + Send {
        Client::join(self, channel)
    }
    fn leave(&self, channel: &str) -> impl Future<Output = Result<()>> + Send {
        Client::leave(self, channel)
    }
    fn create_channel(
        &self,
        name: &str,
        private: bool,
    ) -> impl Future<Output = Result<ChannelInfo>> + Send {
        Client::create_channel(self, name, private)
    }
    fn open_conversation(&self, users: &[String]) -> impl Future<Output = Result<String>> + Send {
        Client::open_conversation(self, users)
    }
}

/// A session client whose API base can move to the one `auth.test` reports.
pub(crate) struct SessionClient {
    session: slack_api::Session,
    /// The current base and a client for it.
    client: RwLock<(Url, Client)>,
}

impl SessionClient {
    pub fn new(session: slack_api::Session, api_base: Url) -> Self {
        let client = Self::build(&session, api_base.clone());
        Self {
            session,
            client: RwLock::new((api_base, client)),
        }
    }

    fn build(session: &slack_api::Session, api_base: Url) -> Client {
        Client::new(session.clone(), api_base, slack_auth::SAFARI_USER_AGENT)
    }

    /// The current client. Cheap: the HTTP client is shared.
    fn client(&self) -> Client {
        self.client.read().unwrap().1.clone()
    }
}

impl SlackSource for SessionClient {
    async fn auth_test(&self) -> Result<AuthTest> {
        self.client().auth_test().await
    }
    async fn user_boot(&self) -> Result<UserBoot> {
        self.client().user_boot().await
    }
    async fn counts(&self) -> Result<Counts> {
        self.client().counts().await
    }
    async fn conversation_history(
        &self,
        channel: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<HistoryPage> {
        self.client()
            .conversation_history(channel, limit, cursor)
            .await
    }
    async fn user_info(&self, user: &str) -> Result<User> {
        self.client().user_info(user).await
    }
    async fn history_range(
        &self,
        channel: &str,
        oldest: Option<&str>,
        latest: Option<&str>,
        inclusive: bool,
        limit: u32,
    ) -> Result<HistoryPage> {
        self.client()
            .history_range(channel, oldest, latest, inclusive, limit)
            .await
    }
    async fn replies(
        &self,
        channel: &str,
        ts: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<HistoryPage> {
        self.client().replies(channel, ts, limit, cursor).await
    }
    async fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        reply_broadcast: bool,
    ) -> Result<Message> {
        self.client()
            .post_message(channel, text, thread_ts, reply_broadcast)
            .await
    }
    async fn update_message(&self, channel: &str, ts: &str, text: &str) -> Result<()> {
        self.client().update_message(channel, ts, text).await
    }
    async fn delete_message(&self, channel: &str, ts: &str) -> Result<()> {
        self.client().delete_message(channel, ts).await
    }
    async fn mark(&self, channel: &str, ts: &str) -> Result<()> {
        self.client().mark(channel, ts).await
    }
    async fn add_reaction(&self, channel: &str, ts: &str, name: &str) -> Result<()> {
        self.client().add_reaction(channel, ts, name).await
    }
    async fn remove_reaction(&self, channel: &str, ts: &str, name: &str) -> Result<()> {
        self.client().remove_reaction(channel, ts, name).await
    }
    async fn search(&self, api_query: &str, page: u32) -> Result<SearchPage> {
        self.client()
            .search_messages(api_query, page, SEARCH_PAGE)
            .await
    }
    async fn get_media(
        &self,
        url: &str,
        max_bytes: usize,
    ) -> std::result::Result<Media, MediaError> {
        self.client().get_media(url, max_bytes).await
    }
    async fn download_media(
        &self,
        url: &str,
        max_bytes: usize,
        allow_html: bool,
        dest: &Path,
    ) -> std::result::Result<Option<String>, MediaError> {
        self.client()
            .download_media(url, max_bytes, allow_html, dest)
            .await
    }
    async fn emoji_list(&self) -> Result<EmojiList> {
        self.client().emoji_list().await
    }
    async fn channel_sections(&self, cursor: Option<&str>) -> Result<SectionsPage> {
        self.client().channel_sections(cursor).await
    }
    async fn create_section(&self, name: &str) -> Result<String> {
        self.client().create_section(name).await
    }
    async fn rename_section(&self, id: &str, name: &str, emoji: &str) -> Result<()> {
        self.client().rename_section(id, name, emoji).await
    }
    async fn delete_section(&self, id: &str) -> Result<()> {
        self.client().delete_section(id).await
    }
    async fn move_channels(
        &self,
        insert: &[(String, Vec<String>)],
        remove: &[(String, Vec<String>)],
    ) -> Result<()> {
        self.client().move_channels(insert, remove).await
    }
    async fn prefs_set(&self, name: &str, value: &str) -> Result<()> {
        self.client().prefs_set(name, value).await
    }
    async fn threads_view(&self, current_ts: Option<&str>, limit: u32) -> Result<ThreadsView> {
        self.client().threads_view(current_ts, limit).await
    }
    async fn thread_mark(
        &self,
        channel: &str,
        thread_ts: &str,
        ts: &str,
        read: bool,
    ) -> Result<()> {
        self.client()
            .thread_mark(channel, thread_ts, ts, read)
            .await
    }
    async fn activity_feed(
        &self,
        types: &[&str],
        cursor: Option<&str>,
        limit: u32,
    ) -> Result<ActivityPage> {
        self.client().activity_feed(types, cursor, limit).await
    }
    async fn activity_mark(&self, entries: &[ActivityEntry], read: bool) -> Result<()> {
        self.client().activity_mark(entries, read).await
    }
    async fn messages_list(
        &self,
        ids: &[(String, Vec<String>)],
    ) -> Result<HashMap<String, Vec<Message>>> {
        self.client().messages_list(ids).await
    }
    async fn saved_list(&self, cursor: Option<&str>) -> Result<SavedPage> {
        self.client().saved_list(cursor).await
    }
    async fn saved_add(&self, channel: &str, ts: &str, due: Option<i64>) -> Result<SavedItem> {
        self.client().saved_add(channel, ts, due).await
    }
    async fn saved_update(&self, channel: &str, ts: &str, update: SavedUpdate) -> Result<()> {
        self.client().saved_update(channel, ts, update).await
    }
    async fn saved_delete(&self, channel: &str, ts: &str) -> Result<()> {
        self.client().saved_delete(channel, ts).await
    }
    async fn files_list(&self, page: u32, count: u32) -> Result<FilesPage> {
        self.client().files_list(page, count).await
    }
    async fn conversations_list(&self, cursor: Option<&str>, limit: u32) -> Result<ChannelsPage> {
        self.client().conversations_list(cursor, limit).await
    }
    async fn join(&self, channel: &str) -> Result<ChannelInfo> {
        self.client().join(channel).await
    }
    async fn leave(&self, channel: &str) -> Result<()> {
        self.client().leave(channel).await
    }
    async fn create_channel(&self, name: &str, private: bool) -> Result<ChannelInfo> {
        self.client().create_channel(name, private).await
    }
    async fn open_conversation(&self, users: &[String]) -> Result<String> {
        self.client().open_conversation(users).await
    }
    fn realtime(&self, team_id: &str) -> Option<Realtime> {
        let config = slack_api::GatewayConfig::new(team_id);
        let gateway =
            slack_api::connect(self.session.clone(), config, slack_auth::SAFARI_USER_AGENT);
        Some(Realtime::gateway(gateway))
    }
    fn set_api_base(&self, api_base: Url) {
        let mut cur = self.client.write().unwrap();
        if cur.0 != api_base {
            let client = Self::build(&self.session, api_base.clone());
            *cur = (api_base, client);
        }
    }
}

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
