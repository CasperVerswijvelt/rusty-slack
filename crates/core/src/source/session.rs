//! `SlackSource` for a signed-in session whose API base can move.

use super::{AppSource, ChannelAdminSource, PeopleSource, SlackSource};
use crate::realtime::Realtime;
use crate::search_state::SEARCH_PAGE;
use slack_api::*;
use std::collections::HashMap;
use std::path::Path;
use std::sync::RwLock;
use url::Url;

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

impl PeopleSource for SessionClient {
    async fn profile_get(&self, user: &str) -> Result<FullProfile> {
        self.client().profile_get(user).await
    }
    async fn team_profile(&self) -> Result<TeamProfile> {
        self.client().team_profile().await
    }
    async fn profile_set(&self, change: &ProfileChange) -> Result<FullProfile> {
        self.client().profile_set(change).await
    }
    async fn lookup_by_email(&self, email: &str) -> Result<slack_api::User> {
        self.client().lookup_by_email(email).await
    }
    async fn usergroup_users(&self, id: &str) -> Result<Vec<String>> {
        self.client().usergroup_users(id).await
    }
}

impl ChannelAdminSource for SessionClient {
    async fn bookmark_edit(
        &self,
        channel: &str,
        id: &str,
        change: &BookmarkChange,
    ) -> Result<Option<Bookmark>> {
        self.client().bookmarks_edit(channel, id, change).await
    }
    async fn bookmark_remove(&self, channel: &str, id: &str) -> Result<()> {
        self.client().bookmarks_remove(channel, id).await
    }
    async fn bookmark_folder_add(
        &self,
        channel: &str,
        title: &str,
        emoji: Option<&str>,
    ) -> Result<Option<Bookmark>> {
        self.client()
            .bookmarks_add_folder(channel, title, emoji)
            .await
    }
    async fn conversation_unarchive(&self, channel: &str) -> Result<()> {
        self.client().unarchive(channel).await
    }
}

impl AppSource for SessionClient {
    async fn me_message(&self, channel: &str, text: &str) -> Result<String> {
        self.client().me_message(channel, text).await
    }
    async fn chat_command(
        &self,
        channel: &str,
        command: &str,
        disp: &str,
        args: Option<&[RichTextBlock]>,
        thread_ts: Option<&str>,
        client_token: &str,
    ) -> Result<CommandReply> {
        self.client()
            .chat_command(channel, command, disp, args, thread_ts, client_token)
            .await
    }
    async fn bot_info(&self, bot: &str) -> Result<slack_api::Bot> {
        self.client().bot_info(bot).await
    }
    async fn block_action(&self, action: &slack_api::BlockAction) -> Result<()> {
        self.client().block_action(action).await
    }
    async fn block_suggestions(
        &self,
        search: &slack_api::BlockSuggestions,
    ) -> Result<Vec<slack_api::OptionGroup>> {
        self.client().block_suggestions(search).await
    }
    async fn attachment_action(&self, action: &slack_api::AttachmentAction) -> Result<()> {
        self.client().attachment_action(action).await
    }
    async fn attachment_suggestions(
        &self,
        search: &slack_api::AttachmentSuggestions,
    ) -> Result<Vec<slack_api::OptionGroup>> {
        self.client().attachment_suggestions(search).await
    }
    async fn view_get(&self, id: &str) -> Result<slack_api::View> {
        self.client().view_get(id).await
    }
    async fn view_submit(&self, submit: &slack_api::ViewSubmit) -> Result<slack_api::SubmitReply> {
        self.client().view_submit(submit).await
    }
    async fn view_close(&self, close: &slack_api::ViewClose) -> Result<()> {
        self.client().view_close(close).await
    }
    async fn app_commands(&self) -> Result<Vec<SlashCommand>> {
        self.client().app_commands().await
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
        self.search_sorted(api_query, page, SearchSort::Relevant)
            .await
    }
    async fn search_sorted(
        &self,
        api_query: &str,
        page: u32,
        sort: SearchSort,
    ) -> Result<SearchPage> {
        self.client()
            .search_messages(api_query, page, SEARCH_PAGE, sort)
            .await
    }
    async fn search_files_sorted(
        &self,
        query: &str,
        page: u32,
        sort: SearchSort,
    ) -> Result<FilePage> {
        self.client()
            .search_files_sorted(query, page, SEARCH_PAGE, sort)
            .await
    }
    async fn search_files(&self, query: &str, page: u32) -> Result<FilePage> {
        self.client().search_files(query, page, SEARCH_PAGE).await
    }
    async fn search_people(&self, scope_id: &str, query: &str, page: u32) -> Result<PeoplePage> {
        self.client()
            .search_people(scope_id, query, page, SEARCH_PAGE)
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
    async fn set_star(&self, channel: &str, starred: bool) -> Result<()> {
        self.client().set_star(channel, starred).await
    }
    async fn starred_page(&self, page: u32) -> Result<StarsPage> {
        self.client().starred_page(page).await
    }
    async fn create_section(&self, name: &str, emoji: &str) -> Result<String> {
        self.client().create_section(name, emoji).await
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
    async fn saved_list(&self, filter: SavedFilter, cursor: Option<&str>) -> Result<SavedPage> {
        self.client().saved_list(filter, cursor).await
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
    async fn files_list(&self, query: &FilesQuery) -> Result<FilesPage> {
        self.client().files_list(query).await
    }
    async fn files_info(&self, file: &str) -> Result<FileEntry> {
        self.client().files_info(file).await
    }
    async fn conversations_list(
        &self,
        cursor: Option<&str>,
        limit: u32,
        listing: ChannelListing,
    ) -> Result<ChannelsPage> {
        self.client()
            .conversations_list(cursor, limit, listing)
            .await
    }
    async fn join(&self, channel: &str) -> Result<ChannelInfo> {
        self.client().join(channel).await
    }
    async fn leave(&self, channel: &str) -> Result<()> {
        self.client().leave(channel).await
    }
    async fn conversations_close(&self, channel: &str) -> Result<()> {
        self.client().conversations_close(channel).await
    }
    async fn create_channel(&self, name: &str, private: bool) -> Result<ChannelInfo> {
        self.client().create_channel(name, private).await
    }
    async fn open_conversation(&self, users: &[String]) -> Result<String> {
        self.client().open_conversation(users).await
    }
    async fn resume_conversation(&self, channel: &str) -> Result<()> {
        self.client().resume_conversation(channel).await
    }
    async fn get_upload_url(
        &self,
        filename: &str,
        length: u64,
        alt_txt: Option<&str>,
    ) -> Result<UploadSlot> {
        let client = self.client();
        client.get_upload_url(filename, length, alt_txt).await
    }
    async fn get_snippet_upload_url(
        &self,
        filename: &str,
        length: u64,
        snippet_type: Option<&str>,
    ) -> Result<UploadSlot> {
        let client = self.client();
        client
            .get_snippet_upload_url(filename, length, snippet_type)
            .await
    }
    async fn upload_bytes<R: tokio::io::AsyncRead + Send + 'static>(
        &self,
        slot: &UploadSlot,
        reader: R,
        length: u64,
        progress: impl Fn(u64) + Send + Sync + 'static,
    ) -> Result<()> {
        self.client()
            .upload_bytes(slot, reader, length, progress)
            .await
    }
    async fn complete_upload(
        &self,
        files: &[(String, String)],
        channel: Option<&str>,
        thread_ts: Option<&str>,
        initial_comment: Option<&str>,
    ) -> Result<CompletedUpload> {
        self.client()
            .complete_upload(files, channel, thread_ts, initial_comment)
            .await
    }
    async fn share_files(&self, args: FilesShare) -> Result<String> {
        self.client().files_share(args).await
    }
    async fn delete_file(&self, file_id: &str) -> Result<()> {
        self.client().files_delete(file_id).await
    }
    async fn users_profile_set_status(
        &self,
        text: &str,
        emoji: &str,
        expiration: i64,
    ) -> Result<()> {
        self.client()
            .users_profile_set_status(text, emoji, expiration)
            .await
    }
    async fn users_prefs_get(
        &self,
        names: &[&str],
    ) -> Result<serde_json::Map<String, serde_json::Value>> {
        self.client().users_prefs_get(names).await
    }
    async fn pins_add(&self, channel: &str, ts: &str) -> Result<()> {
        self.client().pins_add(channel, ts).await
    }
    async fn pins_remove(&self, channel: &str, ts: &str) -> Result<()> {
        self.client().pins_remove(channel, ts).await
    }
    async fn pins_list(&self, channel: &str) -> Result<Vec<PinnedItem>> {
        self.client().pins_list(channel).await
    }
    async fn bookmarks_list(&self, channel: &str) -> Result<Vec<Bookmark>> {
        self.client().bookmarks_list(channel).await
    }
    async fn bookmarks_add(
        &self,
        channel: &str,
        title: &str,
        link: &str,
        emoji: Option<&str>,
        parent: Option<&str>,
    ) -> Result<Option<Bookmark>> {
        self.client()
            .bookmarks_add(channel, title, link, emoji, parent)
            .await
    }
    async fn chat_share_message(
        &self,
        channel: &str,
        ts: &str,
        share_channel: &str,
        text: &str,
    ) -> Result<String> {
        self.client()
            .chat_share_message(channel, ts, share_channel, text)
            .await
    }
    async fn chat_delete_attachment(
        &self,
        channel: &str,
        ts: &str,
        attachment_id: i64,
    ) -> Result<()> {
        self.client()
            .chat_delete_attachment(channel, ts, attachment_id)
            .await
    }
    async fn chat_schedule_message(
        &self,
        channel: &str,
        post_at: i64,
        text: &str,
        thread_ts: Option<&str>,
    ) -> Result<ScheduledMessage> {
        self.client()
            .chat_schedule_message(channel, post_at, text, thread_ts)
            .await
    }
    async fn chat_scheduled_list(
        &self,
        cursor: Option<&str>,
    ) -> Result<(Vec<ScheduledMessage>, Option<String>)> {
        self.client().chat_scheduled_list(cursor).await
    }
    async fn chat_delete_scheduled(&self, channel: &str, id: &str) -> Result<()> {
        self.client().chat_delete_scheduled(channel, id).await
    }
    async fn post_blocks(
        &self,
        channel: &str,
        blocks: &[RichTextBlock],
        client_msg_id: &str,
        thread_ts: Option<&str>,
        broadcast: bool,
    ) -> Result<PostedMessage> {
        self.client()
            .post_blocks(channel, blocks, client_msg_id, thread_ts, broadcast)
            .await
    }
    async fn gifs(&self, query: &str) -> Result<Vec<Gif>> {
        self.client().gifs(query).await
    }
    async fn gif_picker_allowed(&self, team: &str, grid: bool) -> Result<bool> {
        self.client().gif_picker_allowed(team, grid).await
    }
    async fn post_gifs(
        &self,
        channel: &str,
        blocks: &[RichTextBlock],
        gifs: &[Gif],
        client_msg_id: &str,
        thread_ts: Option<&str>,
        broadcast: bool,
    ) -> Result<PostedMessage> {
        self.client()
            .post_gifs(channel, blocks, gifs, client_msg_id, thread_ts, broadcast)
            .await
    }
    async fn update_blocks(&self, channel: &str, ts: &str, blocks: &[RichTextBlock]) -> Result<()> {
        self.client().update_blocks(channel, ts, blocks).await
    }
    async fn schedule_blocks(
        &self,
        channel: &str,
        post_at: i64,
        blocks: &[RichTextBlock],
        thread_ts: Option<&str>,
    ) -> Result<ScheduledMessage> {
        self.client()
            .schedule_blocks(channel, post_at, blocks, thread_ts)
            .await
    }
    async fn conversation_info(&self, channel: &str) -> Result<ConversationInfo> {
        self.client().conversation_info(channel).await
    }
    async fn conversation_members(
        &self,
        channel: &str,
        cursor: Option<&str>,
    ) -> Result<(Vec<String>, Option<String>)> {
        self.client().conversation_members(channel, cursor).await
    }
    async fn conversation_invite(&self, channel: &str, users: &[String]) -> Result<()> {
        self.client().conversation_invite(channel, users).await
    }
    async fn conversation_kick(&self, channel: &str, user: &str) -> Result<()> {
        self.client().conversation_kick(channel, user).await
    }
    async fn conversation_rename(&self, channel: &str, name: &str) -> Result<String> {
        self.client().conversation_rename(channel, name).await
    }
    async fn set_topic(&self, channel: &str, topic: &str) -> Result<()> {
        self.client().set_topic(channel, topic).await
    }
    async fn set_purpose(&self, channel: &str, purpose: &str) -> Result<()> {
        self.client().set_purpose(channel, purpose).await
    }
    async fn archive(&self, channel: &str) -> Result<()> {
        self.client().archive(channel).await
    }
    async fn permissions_info(
        &self,
        user: &str,
        channel: Option<&str>,
        names: &[&str],
    ) -> Result<Vec<String>> {
        self.client().permissions_info(user, channel, names).await
    }
    async fn set_presence(&self, away: bool) -> Result<()> {
        self.client().set_presence(away).await
    }
    async fn users_get_presence(&self) -> Result<OwnPresence> {
        self.client().users_get_presence().await
    }
    async fn dnd_info(&self) -> Result<DndInfo> {
        self.client().dnd_info().await
    }
    async fn dnd_info_of(&self, user: &str) -> Result<DndInfo> {
        self.client().dnd_info_of(user).await
    }
    async fn dnd_set_snooze(&self, minutes: u32) -> Result<DndInfo> {
        self.client().dnd_set_snooze(minutes).await
    }
    async fn dnd_end_snooze(&self) -> Result<()> {
        self.client().dnd_end_snooze().await
    }
    async fn prefs_set_many(
        &self,
        prefs: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<()> {
        self.client().prefs_set_many(prefs).await
    }
    async fn prefs_set_notification(
        &self,
        name: &str,
        value: &str,
        target: &NotifyTarget,
        sync: bool,
    ) -> Result<()> {
        self.client()
            .prefs_set_notification(name, value, target, sync)
            .await
    }
    async fn usergroups_list(&self, include_users: bool) -> Result<Vec<UserGroup>> {
        self.client().usergroups_list(include_users).await
    }
    async fn edge_users_search(
        &self,
        scope_id: &str,
        query: &str,
        count: u32,
        channel: Option<&str>,
    ) -> Result<Vec<User>> {
        self.client()
            .edge_users_search(scope_id, query, count, channel)
            .await
    }
    async fn edge_channel_users(
        &self,
        scope_id: &str,
        channel: &str,
        filter: EdgeFilter,
        marker: Option<&str>,
    ) -> Result<(Vec<User>, Option<String>)> {
        self.client()
            .edge_channel_users(scope_id, channel, filter, marker)
            .await
    }
    fn realtime(&self, team_id: &str) -> Option<Realtime> {
        let config = slack_api::GatewayConfig::new(team_id);
        let gateway =
            slack_api::connect(self.session.clone(), config, slack_auth::SAFARI_USER_AGENT);
        Some(Realtime::gateway(gateway))
    }
    fn woke(&self) {
        let mut cur = self.client.write().unwrap();
        let client = Self::build(&self.session, cur.0.clone()).with_limits_of(&cur.1);
        cur.1 = client;
    }
    fn clock_offset(&self) -> i64 {
        self.client.read().unwrap().1.clock_offset()
    }
    fn set_api_base(&self, api_base: Url) {
        let mut cur = self.client.write().unwrap();
        if cur.0 != api_base {
            let client = Self::build(&self.session, api_base.clone()).with_limits_of(&cur.1);
            *cur = (api_base, client);
        }
    }
}
