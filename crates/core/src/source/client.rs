//! `SlackSource` for the plain API client: forwards every call.

use super::SlackSource;
use crate::search_state::SEARCH_PAGE;
use slack_api::*;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;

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
    fn get_upload_url(
        &self,
        filename: &str,
        length: u64,
    ) -> impl Future<Output = Result<UploadSlot>> + Send {
        Client::get_upload_url(self, filename, length)
    }
    fn upload_bytes<R: tokio::io::AsyncRead + Send + 'static>(
        &self,
        slot: &UploadSlot,
        reader: R,
        length: u64,
        progress: impl Fn(u64) + Send + Sync + 'static,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::upload_bytes(self, slot, reader, length, progress)
    }
    fn complete_upload(
        &self,
        files: &[(String, String)],
        channel: &str,
        thread_ts: Option<&str>,
        initial_comment: Option<&str>,
    ) -> impl Future<Output = Result<CompletedUpload>> + Send {
        Client::complete_upload(self, files, channel, thread_ts, initial_comment)
    }
}
