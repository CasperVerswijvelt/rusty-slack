//! `SlackSource` for the plain API client: forwards every call.

use super::{AppSource, ChannelAdminSource, PeopleSource, SlackSource};
use crate::search_state::SEARCH_PAGE;
use slack_api::*;
use std::collections::HashMap;
use std::future::Future;
use std::path::Path;

impl PeopleSource for Client {
    fn profile_get(&self, user: &str) -> impl Future<Output = Result<FullProfile>> + Send {
        Client::profile_get(self, user)
    }
    fn team_profile(&self) -> impl Future<Output = Result<TeamProfile>> + Send {
        Client::team_profile(self)
    }
    fn profile_set(
        &self,
        change: &ProfileChange,
    ) -> impl Future<Output = Result<FullProfile>> + Send {
        Client::profile_set(self, change)
    }
    fn lookup_by_email(&self, email: &str) -> impl Future<Output = Result<slack_api::User>> + Send {
        Client::lookup_by_email(self, email)
    }
    fn usergroup_users(&self, id: &str) -> impl Future<Output = Result<Vec<String>>> + Send {
        Client::usergroup_users(self, id)
    }
}

impl ChannelAdminSource for Client {
    fn bookmark_edit(
        &self,
        channel: &str,
        id: &str,
        change: &BookmarkChange,
    ) -> impl Future<Output = Result<Option<Bookmark>>> + Send {
        Client::bookmarks_edit(self, channel, id, change)
    }
    fn bookmark_remove(&self, channel: &str, id: &str) -> impl Future<Output = Result<()>> + Send {
        Client::bookmarks_remove(self, channel, id)
    }
    fn bookmark_folder_add(
        &self,
        channel: &str,
        title: &str,
        emoji: Option<&str>,
    ) -> impl Future<Output = Result<Option<Bookmark>>> + Send {
        Client::bookmarks_add_folder(self, channel, title, emoji)
    }
    fn conversation_unarchive(&self, channel: &str) -> impl Future<Output = Result<()>> + Send {
        Client::unarchive(self, channel)
    }
}

impl AppSource for Client {
    fn me_message(&self, channel: &str, text: &str) -> impl Future<Output = Result<String>> + Send {
        Client::me_message(self, channel, text)
    }
    fn chat_command(
        &self,
        channel: &str,
        command: &str,
        disp: &str,
        args: Option<&[RichTextBlock]>,
        thread_ts: Option<&str>,
        client_token: &str,
    ) -> impl Future<Output = Result<CommandReply>> + Send {
        Client::chat_command(self, channel, command, disp, args, thread_ts, client_token)
    }
    fn bot_info(&self, bot: &str) -> impl Future<Output = Result<slack_api::Bot>> + Send {
        Client::bot_info(self, bot)
    }
    fn block_action(
        &self,
        action: &slack_api::BlockAction,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::block_action(self, action)
    }
    fn block_suggestions(
        &self,
        search: &slack_api::BlockSuggestions,
    ) -> impl Future<Output = Result<Vec<slack_api::OptionGroup>>> + Send {
        Client::block_suggestions(self, search)
    }
    fn attachment_action(
        &self,
        action: &slack_api::AttachmentAction,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::attachment_action(self, action)
    }
    fn attachment_suggestions(
        &self,
        search: &slack_api::AttachmentSuggestions,
    ) -> impl Future<Output = Result<Vec<slack_api::OptionGroup>>> + Send {
        Client::attachment_suggestions(self, search)
    }
    fn view_get(&self, id: &str) -> impl Future<Output = Result<slack_api::View>> + Send {
        Client::view_get(self, id)
    }
    fn view_submit(
        &self,
        submit: &slack_api::ViewSubmit,
    ) -> impl Future<Output = Result<slack_api::SubmitReply>> + Send {
        Client::view_submit(self, submit)
    }
    fn view_close(&self, close: &slack_api::ViewClose) -> impl Future<Output = Result<()>> + Send {
        Client::view_close(self, close)
    }
    fn app_commands(&self) -> impl Future<Output = Result<Vec<SlashCommand>>> + Send {
        Client::app_commands(self)
    }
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
        Client::search_messages(self, api_query, page, SEARCH_PAGE, SearchSort::Relevant)
    }
    fn search_sorted(
        &self,
        api_query: &str,
        page: u32,
        sort: SearchSort,
    ) -> impl Future<Output = Result<SearchPage>> + Send {
        Client::search_messages(self, api_query, page, SEARCH_PAGE, sort)
    }
    fn search_files_sorted(
        &self,
        query: &str,
        page: u32,
        sort: SearchSort,
    ) -> impl Future<Output = Result<FilePage>> + Send {
        Client::search_files_sorted(self, query, page, SEARCH_PAGE, sort)
    }
    fn search_files(
        &self,
        query: &str,
        page: u32,
    ) -> impl Future<Output = Result<FilePage>> + Send {
        Client::search_files(self, query, page, SEARCH_PAGE)
    }
    fn search_people(
        &self,
        scope_id: &str,
        query: &str,
        page: u32,
    ) -> impl Future<Output = Result<PeoplePage>> + Send {
        Client::search_people(self, scope_id, query, page, SEARCH_PAGE)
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
    async fn set_star(&self, channel: &str, starred: bool) -> Result<()> {
        if starred {
            Client::star_conversation(self, channel).await
        } else {
            Client::unstar_conversation(self, channel).await
        }
    }
    fn starred_page(&self, page: u32) -> impl Future<Output = Result<StarsPage>> + Send {
        Client::stars_list(self, page)
    }
    fn create_section(
        &self,
        name: &str,
        emoji: &str,
    ) -> impl Future<Output = Result<String>> + Send {
        Client::create_section(self, name, emoji)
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
    fn saved_list(
        &self,
        filter: SavedFilter,
        cursor: Option<&str>,
    ) -> impl Future<Output = Result<SavedPage>> + Send {
        Client::saved_list(self, filter, cursor)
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
    fn files_list(&self, query: &FilesQuery) -> impl Future<Output = Result<FilesPage>> + Send {
        Client::files_list(self, query)
    }
    fn files_info(&self, file: &str) -> impl Future<Output = Result<FileEntry>> + Send {
        Client::files_info(self, file)
    }
    fn conversations_list(
        &self,
        cursor: Option<&str>,
        limit: u32,
        listing: ChannelListing,
    ) -> impl Future<Output = Result<ChannelsPage>> + Send {
        Client::conversations_list(self, cursor, limit, listing)
    }
    fn join(&self, channel: &str) -> impl Future<Output = Result<ChannelInfo>> + Send {
        Client::join(self, channel)
    }
    fn leave(&self, channel: &str) -> impl Future<Output = Result<()>> + Send {
        Client::leave(self, channel)
    }
    fn conversations_close(&self, channel: &str) -> impl Future<Output = Result<()>> + Send {
        Client::conversations_close(self, channel)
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
    fn resume_conversation(&self, channel: &str) -> impl Future<Output = Result<()>> + Send {
        Client::resume_conversation(self, channel)
    }
    fn get_upload_url(
        &self,
        filename: &str,
        length: u64,
        alt_txt: Option<&str>,
    ) -> impl Future<Output = Result<UploadSlot>> + Send {
        Client::get_upload_url(self, filename, length, alt_txt)
    }
    fn get_snippet_upload_url(
        &self,
        filename: &str,
        length: u64,
        snippet_type: Option<&str>,
    ) -> impl Future<Output = Result<UploadSlot>> + Send {
        Client::get_snippet_upload_url(self, filename, length, snippet_type)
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
        channel: Option<&str>,
        thread_ts: Option<&str>,
        initial_comment: Option<&str>,
    ) -> impl Future<Output = Result<CompletedUpload>> + Send {
        Client::complete_upload(self, files, channel, thread_ts, initial_comment)
    }
    fn share_files(&self, args: FilesShare) -> impl Future<Output = Result<String>> + Send {
        Client::files_share(self, args)
    }
    fn delete_file(&self, file_id: &str) -> impl Future<Output = Result<()>> + Send {
        Client::files_delete(self, file_id)
    }
    fn users_profile_set_status(
        &self,
        text: &str,
        emoji: &str,
        expiration: i64,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::users_profile_set_status(self, text, emoji, expiration)
    }
    fn users_prefs_get(
        &self,
        names: &[&str],
    ) -> impl Future<Output = Result<serde_json::Map<String, serde_json::Value>>> + Send {
        Client::users_prefs_get(self, names)
    }
    fn pins_add(&self, channel: &str, ts: &str) -> impl Future<Output = Result<()>> + Send {
        Client::pins_add(self, channel, ts)
    }
    fn pins_remove(&self, channel: &str, ts: &str) -> impl Future<Output = Result<()>> + Send {
        Client::pins_remove(self, channel, ts)
    }
    fn pins_list(&self, channel: &str) -> impl Future<Output = Result<Vec<PinnedItem>>> + Send {
        Client::pins_list(self, channel)
    }
    fn bookmarks_list(&self, channel: &str) -> impl Future<Output = Result<Vec<Bookmark>>> + Send {
        Client::bookmarks_list(self, channel)
    }
    fn bookmarks_add(
        &self,
        channel: &str,
        title: &str,
        link: &str,
        emoji: Option<&str>,
        parent: Option<&str>,
    ) -> impl Future<Output = Result<Option<Bookmark>>> + Send {
        Client::bookmarks_add(self, channel, title, link, emoji, parent)
    }
    fn chat_share_message(
        &self,
        channel: &str,
        ts: &str,
        share_channel: &str,
        text: &str,
    ) -> impl Future<Output = Result<String>> + Send {
        Client::chat_share_message(self, channel, ts, share_channel, text)
    }
    fn chat_delete_attachment(
        &self,
        channel: &str,
        ts: &str,
        attachment_id: i64,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::chat_delete_attachment(self, channel, ts, attachment_id)
    }
    fn chat_schedule_message(
        &self,
        channel: &str,
        post_at: i64,
        text: &str,
        thread_ts: Option<&str>,
    ) -> impl Future<Output = Result<ScheduledMessage>> + Send {
        Client::chat_schedule_message(self, channel, post_at, text, thread_ts)
    }
    fn chat_scheduled_list(
        &self,
        cursor: Option<&str>,
    ) -> impl Future<Output = Result<(Vec<ScheduledMessage>, Option<String>)>> + Send {
        Client::chat_scheduled_list(self, cursor)
    }
    fn chat_delete_scheduled(
        &self,
        channel: &str,
        id: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::chat_delete_scheduled(self, channel, id)
    }
    fn post_blocks(
        &self,
        channel: &str,
        blocks: &[RichTextBlock],
        client_msg_id: &str,
        thread_ts: Option<&str>,
        broadcast: bool,
    ) -> impl Future<Output = Result<PostedMessage>> + Send {
        Client::post_blocks(self, channel, blocks, client_msg_id, thread_ts, broadcast)
    }
    fn gifs(&self, query: &str) -> impl Future<Output = Result<Vec<Gif>>> + Send {
        Client::gifs(self, query)
    }
    fn gif_picker_allowed(
        &self,
        team: &str,
        grid: bool,
    ) -> impl Future<Output = Result<bool>> + Send {
        Client::gif_picker_allowed(self, team, grid)
    }
    fn post_gifs(
        &self,
        channel: &str,
        blocks: &[RichTextBlock],
        gifs: &[Gif],
        client_msg_id: &str,
        thread_ts: Option<&str>,
        broadcast: bool,
    ) -> impl Future<Output = Result<PostedMessage>> + Send {
        Client::post_gifs(
            self,
            channel,
            blocks,
            gifs,
            client_msg_id,
            thread_ts,
            broadcast,
        )
    }
    fn update_blocks(
        &self,
        channel: &str,
        ts: &str,
        blocks: &[RichTextBlock],
    ) -> impl Future<Output = Result<()>> + Send {
        Client::update_blocks(self, channel, ts, blocks)
    }
    fn schedule_blocks(
        &self,
        channel: &str,
        post_at: i64,
        blocks: &[RichTextBlock],
        thread_ts: Option<&str>,
    ) -> impl Future<Output = Result<ScheduledMessage>> + Send {
        Client::schedule_blocks(self, channel, post_at, blocks, thread_ts)
    }
    fn conversation_info(
        &self,
        channel: &str,
    ) -> impl Future<Output = Result<ConversationInfo>> + Send {
        Client::conversation_info(self, channel)
    }
    fn conversation_members(
        &self,
        channel: &str,
        cursor: Option<&str>,
    ) -> impl Future<Output = Result<(Vec<String>, Option<String>)>> + Send {
        Client::conversation_members(self, channel, cursor)
    }
    fn conversation_invite(
        &self,
        channel: &str,
        users: &[String],
    ) -> impl Future<Output = Result<()>> + Send {
        Client::conversation_invite(self, channel, users)
    }
    fn conversation_kick(
        &self,
        channel: &str,
        user: &str,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::conversation_kick(self, channel, user)
    }
    fn conversation_rename(
        &self,
        channel: &str,
        name: &str,
    ) -> impl Future<Output = Result<String>> + Send {
        Client::conversation_rename(self, channel, name)
    }
    fn set_topic(&self, channel: &str, topic: &str) -> impl Future<Output = Result<()>> + Send {
        Client::set_topic(self, channel, topic)
    }
    fn set_purpose(&self, channel: &str, purpose: &str) -> impl Future<Output = Result<()>> + Send {
        Client::set_purpose(self, channel, purpose)
    }
    fn archive(&self, channel: &str) -> impl Future<Output = Result<()>> + Send {
        Client::archive(self, channel)
    }
    fn permissions_info(
        &self,
        user: &str,
        channel: Option<&str>,
        names: &[&str],
    ) -> impl Future<Output = Result<Vec<String>>> + Send {
        Client::permissions_info(self, user, channel, names)
    }
    fn set_presence(&self, away: bool) -> impl Future<Output = Result<()>> + Send {
        Client::set_presence(self, away)
    }
    fn users_get_presence(&self) -> impl Future<Output = Result<OwnPresence>> + Send {
        Client::users_get_presence(self)
    }
    fn dnd_info(&self) -> impl Future<Output = Result<DndInfo>> + Send {
        Client::dnd_info(self)
    }
    fn dnd_info_of(&self, user: &str) -> impl Future<Output = Result<DndInfo>> + Send {
        Client::dnd_info_of(self, user)
    }
    fn dnd_set_snooze(&self, minutes: u32) -> impl Future<Output = Result<DndInfo>> + Send {
        Client::dnd_set_snooze(self, minutes)
    }
    fn dnd_end_snooze(&self) -> impl Future<Output = Result<()>> + Send {
        Client::dnd_end_snooze(self)
    }
    fn prefs_set_many(
        &self,
        prefs: &serde_json::Map<String, serde_json::Value>,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::prefs_set_many(self, prefs)
    }
    fn prefs_set_notification(
        &self,
        name: &str,
        value: &str,
        target: &NotifyTarget,
        sync: bool,
    ) -> impl Future<Output = Result<()>> + Send {
        Client::prefs_set_notification(self, name, value, target, sync)
    }
    fn usergroups_list(
        &self,
        include_users: bool,
    ) -> impl Future<Output = Result<Vec<UserGroup>>> + Send {
        Client::usergroups_list(self, include_users)
    }
    fn edge_users_search(
        &self,
        scope_id: &str,
        query: &str,
        count: u32,
        channel: Option<&str>,
    ) -> impl Future<Output = Result<Vec<User>>> + Send {
        Client::edge_users_search(self, scope_id, query, count, channel)
    }
    fn edge_channel_users(
        &self,
        scope_id: &str,
        channel: &str,
        filter: EdgeFilter,
        marker: Option<&str>,
    ) -> impl Future<Output = Result<(Vec<User>, Option<String>)>> + Send {
        Client::edge_channel_users(self, scope_id, channel, filter, marker)
    }
}
