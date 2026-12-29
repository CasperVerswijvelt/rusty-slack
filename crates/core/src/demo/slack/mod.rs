//! [`DemoSource`] as a [`SlackSource`]. Method bodies live in the area modules; the trait impl
//! forwards to them. Conversions to API types are in `convert`.

use super::*;
use crate::AppSource;
use slack_api::SearchSort;

mod channel_admin;
mod content;
mod convert;
pub(crate) mod files;
mod messages;
mod people;
mod session;

pub(crate) use convert::api_message;
pub(super) use convert::{api_conv, api_user, range_page};
pub(crate) use files::api_file;

/// Writes apply to the demo store only (D23): nothing leaves the process.
impl AppSource for DemoSource {
    fn app_actions(&self) -> bool {
        true
    }
    async fn me_message(&self, channel: &str, text: &str) -> slack_api::Result<String> {
        let ts = self
            .post(channel, text, None, false, Vec::new(), Vec::new())?
            .ts;
        self.change(channel, &ts, |m| m.subtype = Some("me_message".into()))?;
        Ok(ts)
    }
    async fn app_commands(&self) -> slack_api::Result<Vec<slack_api::SlashCommand>> {
        Ok(super::slash::commands())
    }
    async fn chat_command(
        &self,
        channel: &str,
        command: &str,
        _: &str,
        _: Option<&[slack_api::RichTextBlock]>,
        thread_ts: Option<&str>,
        _: &str,
    ) -> slack_api::Result<slack_api::CommandReply> {
        if command.trim_start_matches('/') == "giphy" {
            self.emit(super::slash::giphy(channel, &self.next_ts(), thread_ts));
            return Ok(Default::default());
        }
        Ok(super::slash::reply(command))
    }
    async fn bot_info(&self, id: &str) -> slack_api::Result<slack_api::Bot> {
        Ok(super::dialogs::booker(id).unwrap_or_else(super::slash::giphy_bot))
    }
    async fn view_get(&self, id: &str) -> slack_api::Result<slack_api::View> {
        super::dialogs::view_get(id).await
    }
    async fn view_submit(
        &self,
        s: &slack_api::ViewSubmit,
    ) -> slack_api::Result<slack_api::SubmitReply> {
        self.dialog_submitted(s).await
    }
    async fn block_action(&self, action: &slack_api::BlockAction) -> slack_api::Result<()> {
        let event = super::slash::giphy_pressed(action).or_else(|| self.dialog_asked(action));
        if let Some(event) = event {
            self.emit(event);
            return Ok(());
        }
        self.app_used(action).await
    }
    async fn attachment_action(
        &self,
        action: &slack_api::AttachmentAction,
    ) -> slack_api::Result<()> {
        self.legacy_app_used(action).await
    }
    async fn block_suggestions(
        &self,
        s: &slack_api::BlockSuggestions,
    ) -> slack_api::Result<Vec<slack_api::OptionGroup>> {
        self.app_suggests(s).await
    }
    async fn attachment_suggestions(
        &self,
        s: &slack_api::AttachmentSuggestions,
    ) -> slack_api::Result<Vec<slack_api::OptionGroup>> {
        self.legacy_app_suggests(s).await
    }
}

impl SlackSource for DemoSource {
    fn realtime(&self, _team_id: &str) -> Option<Realtime> {
        self.realtime_stream()
    }

    fn demo_dialogs(&self) -> bool {
        true
    }

    fn demo_live(&self) -> bool {
        self.live
    }

    fn demo_tick(&self, open: Option<&str>) {
        self.tick(open);
    }

    fn demo_miss(&self, open: Option<&str>, count: usize) {
        self.miss(open, count);
    }

    fn demo_typing(&self, open: Option<&str>) {
        self.typing_ahead(open);
    }

    fn demo_tick_every(&self) -> Duration {
        // Benchmarks only (`test-support`): a busier workspace than the profile's one event per few seconds.
        #[cfg(feature = "test-support")]
        if let Some(ms) = std::env::var("RUSTY_SLACK_DEMO_TICK_MS")
            .ok()
            .and_then(|v| v.parse().ok())
        {
            return Duration::from_millis(ms);
        }
        self.p.tick
    }

    async fn channel_sections(
        &self,
        _: Option<&str>,
    ) -> slack_api::Result<slack_api::SectionsPage> {
        Ok(self.sections.page())
    }
    async fn create_section(&self, name: &str, emoji: &str) -> slack_api::Result<String> {
        Ok(self.sections.create(name, emoji))
    }
    async fn rename_section(&self, id: &str, name: &str, emoji: &str) -> slack_api::Result<()> {
        self.sections.rename(id, name, emoji);
        Ok(())
    }
    async fn delete_section(&self, id: &str) -> slack_api::Result<()> {
        self.sections.delete(id);
        Ok(())
    }
    async fn move_channels(
        &self,
        insert: &[(String, Vec<String>)],
        remove: &[(String, Vec<String>)],
    ) -> slack_api::Result<()> {
        self.sections.move_channels(insert, remove);
        Ok(())
    }
    async fn set_star(&self, channel: &str, starred: bool) -> slack_api::Result<()> {
        self.sections.set_star(channel, starred);
        Ok(())
    }
    async fn prefs_set(&self, name: &str, value: &str) -> slack_api::Result<()> {
        self.notify.set_pref(name, value);
        Ok(())
    }
    async fn threads_view(
        &self,
        current_ts: Option<&str>,
        _: u32,
    ) -> slack_api::Result<slack_api::ThreadsView> {
        self.read(|s| self.views.threads(s, current_ts))
    }
    async fn thread_mark(
        &self,
        _: &str,
        thread_ts: &str,
        _: &str,
        read: bool,
    ) -> slack_api::Result<()> {
        self.views.mark(thread_ts, read);
        Ok(())
    }
    async fn activity_feed(
        &self,
        types: &[&str],
        cursor: Option<&str>,
        _: u32,
    ) -> slack_api::Result<slack_api::ActivityPage> {
        super::lag().await;
        let u = self.p.users;
        let people = super::activity::People {
            me: self.p.self_id(),
            reactors: [u[1 % u.len()].0, u[2 % u.len()].0],
        };
        self.read(|s| self.activity.feed(s, &people, types, cursor))
    }
    async fn activity_mark(
        &self,
        entries: &[slack_api::ActivityEntry],
        read: bool,
    ) -> slack_api::Result<()> {
        self.activity.mark(entries, read);
        Ok(())
    }
    async fn messages_list(
        &self,
        ids: &[(String, Vec<String>)],
    ) -> slack_api::Result<HashMap<String, Vec<Message>>> {
        self.read(|s| super::activity::messages(s, ids, api_message))
    }
    async fn saved_list(
        &self,
        filter: slack_api::SavedFilter,
        _: Option<&str>,
    ) -> slack_api::Result<slack_api::SavedPage> {
        self.read(|s| self.saved.list(s, self.p.self_id(), self.tz, filter))
    }
    async fn saved_add(
        &self,
        channel: &str,
        ts: &str,
        due: Option<i64>,
    ) -> slack_api::Result<slack_api::SavedItem> {
        let me = self.p.self_id();
        self.read(|s| self.saved.add(s, me, self.tz, channel, ts, due))
    }
    async fn saved_update(
        &self,
        channel: &str,
        ts: &str,
        update: slack_api::SavedUpdate,
    ) -> slack_api::Result<()> {
        let me = self.p.self_id();
        self.read(|s| self.saved.update(s, me, self.tz, channel, ts, Some(update)))
    }
    async fn saved_delete(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        let me = self.p.self_id();
        self.read(|s| self.saved.update(s, me, self.tz, channel, ts, None))
    }
    async fn conversations_list(
        &self,
        cursor: Option<&str>,
        limit: u32,
        listing: slack_api::ChannelListing,
    ) -> slack_api::Result<slack_api::ChannelsPage> {
        // Paged as Slack's: the cursor is where the next page starts.
        let all = self.channel_list_demo(listing)?;
        let from = cursor.and_then(|c| c.parse().ok()).unwrap_or(0);
        let to = from + limit as usize;
        Ok(slack_api::ChannelsPage {
            next_cursor: (to < all.len()).then(|| to.to_string()),
            channels: all.into_iter().skip(from).take(limit as usize).collect(),
        })
    }
    async fn join(&self, channel: &str) -> slack_api::Result<slack_api::ChannelInfo> {
        self.channels.join(&self.store.lock().unwrap(), channel)
    }
    async fn leave(&self, channel: &str) -> slack_api::Result<()> {
        self.channels.leave(&self.store.lock().unwrap(), channel)
    }
    async fn conversations_close(&self, channel: &str) -> slack_api::Result<()> {
        self.channels.close(&self.store.lock().unwrap(), channel)
    }
    async fn create_channel(
        &self,
        name: &str,
        private: bool,
    ) -> slack_api::Result<slack_api::ChannelInfo> {
        self.channels
            .create(&self.store.lock().unwrap(), name, private)
    }
    async fn open_conversation(&self, users: &[String]) -> slack_api::Result<String> {
        self.channels.open(&self.store.lock().unwrap(), users)
    }
    async fn resume_conversation(&self, channel: &str) -> slack_api::Result<()> {
        self.channels.resume(channel);
        Ok(())
    }
    /// Kept in the demo's own user record, so a refetch of you shows it too.
    async fn users_profile_set_status(
        &self,
        text: &str,
        emoji: &str,
        expiration: i64,
    ) -> slack_api::Result<()> {
        self.set_status(text, emoji, expiration)
    }
    async fn pins_add(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.change(channel, ts, |m| crate::pins::set_pinned(m, channel, true))?;
        self.pin_state.add(channel, ts, self.p.self_id());
        Ok(())
    }
    async fn pins_remove(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.change(channel, ts, |m| crate::pins::set_pinned(m, channel, false))?;
        self.pin_state.remove(channel, ts);
        Ok(())
    }
    async fn pins_list(&self, channel: &str) -> slack_api::Result<Vec<slack_api::PinnedItem>> {
        super::lag().await;
        self.pin_state.list(self, channel)
    }
    async fn bookmarks_list(&self, channel: &str) -> slack_api::Result<Vec<slack_api::Bookmark>> {
        super::lag().await;
        Ok(self.pin_state.bookmarks(channel))
    }
    async fn bookmarks_add(
        &self,
        channel: &str,
        title: &str,
        link: &str,
        emoji: Option<&str>,
        parent: Option<&str>,
    ) -> slack_api::Result<Option<slack_api::Bookmark>> {
        let link = Some(link);
        let state = &self.pin_state;
        Ok(Some(
            state.add_bookmark(channel, title, link, emoji, parent),
        ))
    }
    async fn users_prefs_get(
        &self,
        _: &[&str],
    ) -> slack_api::Result<serde_json::Map<String, serde_json::Value>> {
        let mut prefs = self.prefs();
        prefs.extend(self.notify.prefs());
        Ok(prefs)
    }
    async fn usergroups_list(
        &self,
        include_users: bool,
    ) -> slack_api::Result<Vec<slack_api::UserGroup>> {
        Ok(self.groups(include_users))
    }
    async fn edge_users_search(
        &self,
        _: &str,
        query: &str,
        count: u32,
        _: Option<&str>,
    ) -> slack_api::Result<Vec<slack_api::User>> {
        let mut found = self.edge_search(query);
        found.truncate(count as usize);
        Ok(found)
    }
    async fn set_presence(&self, away: bool) -> slack_api::Result<()> {
        self.away.store(away, Ordering::SeqCst);
        Ok(())
    }
    async fn users_get_presence(&self) -> slack_api::Result<slack_api::OwnPresence> {
        let manual_away = self.away.load(Ordering::SeqCst);
        Ok(slack_api::OwnPresence {
            presence: if manual_away {
                Presence::Away
            } else {
                Presence::Active
            },
            manual_away,
        })
    }
    async fn dnd_info(&self) -> slack_api::Result<slack_api::DndInfo> {
        Ok(self.notify.dnd_info())
    }
    async fn dnd_info_of(&self, user: &str) -> slack_api::Result<slack_api::DndInfo> {
        Ok(super::channels::pause_of(user))
    }
    async fn dnd_set_snooze(&self, minutes: u32) -> slack_api::Result<slack_api::DndInfo> {
        Ok(self.notify.set_snooze(minutes))
    }
    async fn dnd_end_snooze(&self) -> slack_api::Result<()> {
        self.notify.end_snooze();
        Ok(())
    }
    async fn prefs_set_many(
        &self,
        prefs: &serde_json::Map<String, serde_json::Value>,
    ) -> slack_api::Result<()> {
        self.notify.set_many(prefs);
        Ok(())
    }
    async fn prefs_set_notification(
        &self,
        name: &str,
        value: &str,
        target: &slack_api::NotifyTarget,
        _: bool,
    ) -> slack_api::Result<()> {
        self.notify.set_notification(name, value, target);
        Ok(())
    }
    async fn conversation_invite(&self, channel: &str, users: &[String]) -> slack_api::Result<()> {
        self.invite_demo(channel, users)
    }
    async fn conversation_kick(&self, channel: &str, user: &str) -> slack_api::Result<()> {
        self.kick_demo(channel, user)
    }
    async fn conversation_rename(&self, channel: &str, name: &str) -> slack_api::Result<String> {
        self.rename_demo(channel, name)
    }
    async fn set_topic(&self, channel: &str, topic: &str) -> slack_api::Result<()> {
        self.set_note_demo(channel, topic, false)
    }
    async fn set_purpose(&self, channel: &str, purpose: &str) -> slack_api::Result<()> {
        self.set_note_demo(channel, purpose, true)
    }
    async fn archive(&self, channel: &str) -> slack_api::Result<()> {
        self.archive_demo(channel)
    }
    async fn conversation_info(
        &self,
        channel: &str,
    ) -> slack_api::Result<slack_api::ConversationInfo> {
        super::lag().await;
        self.info_demo(channel)
    }
    async fn conversation_members(
        &self,
        channel: &str,
        _: Option<&str>,
    ) -> slack_api::Result<(Vec<String>, Option<String>)> {
        Ok((self.member_ids(channel), None))
    }
    /// You may do everything the demo offers.
    async fn permissions_info(
        &self,
        _: &str,
        _: Option<&str>,
        names: &[&str],
    ) -> slack_api::Result<Vec<String>> {
        Ok(names.iter().map(|n| n.to_string()).collect())
    }
    async fn edge_channel_users(
        &self,
        _: &str,
        channel: &str,
        filter: slack_api::EdgeFilter,
        _: Option<&str>,
    ) -> slack_api::Result<(Vec<slack_api::User>, Option<String>)> {
        let users = match filter {
            slack_api::EdgeFilter::Apps => self.apps_demo(),
            slack_api::EdgeFilter::Everyone => self
                .member_ids(channel)
                .iter()
                .filter_map(|id| self.p.users.iter().find(|u| u.0 == id.as_str()))
                .map(|(i, h, r, d)| {
                    api_user(UserRecord {
                        id: (*i).into(),
                        name: (*h).into(),
                        real_name: (*r).into(),
                        display_name: (*d).into(),
                        ..UserRecord::default()
                    })
                })
                .collect(),
        };
        Ok((users, None))
    }
    async fn chat_share_message(
        &self,
        channel: &str,
        ts: &str,
        share_channel: &str,
        text: &str,
    ) -> slack_api::Result<String> {
        self.forward(channel, ts, share_channel, text)
    }
    async fn files_list(
        &self,
        query: &slack_api::FilesQuery,
    ) -> slack_api::Result<slack_api::FilesPage> {
        Ok(files::list(&*self.index()?, query))
    }
    async fn files_info(&self, file: &str) -> slack_api::Result<slack_api::FileEntry> {
        files::info(&*self.index()?, file)
    }

    async fn search(&self, api_query: &str, page: u32) -> slack_api::Result<slack_api::SearchPage> {
        self.search_demo(api_query, page, SearchSort::Relevant)
    }
    async fn search_sorted(
        &self,
        api_query: &str,
        page: u32,
        sort: SearchSort,
    ) -> slack_api::Result<slack_api::SearchPage> {
        self.search_demo(api_query, page, sort)
    }
    async fn search_files_sorted(
        &self,
        query: &str,
        page: u32,
        sort: SearchSort,
    ) -> slack_api::Result<slack_api::FilePage> {
        let index = self.index()?;
        let marks = self.marks()?;
        Ok(super::search::files(
            &index, &marks, query, page, self.tz, sort,
        ))
    }
    async fn search_files(&self, query: &str, page: u32) -> slack_api::Result<slack_api::FilePage> {
        self.search_files_sorted(query, page, SearchSort::Relevant)
            .await
    }
    async fn search_people(
        &self,
        _scope_id: &str,
        query: &str,
        page: u32,
    ) -> slack_api::Result<slack_api::PeoplePage> {
        let people = if page > 1 {
            Vec::new()
        } else {
            self.edge_search(query)
        };
        Ok(slack_api::PeoplePage {
            total: Some(people.len() as u32),
            page,
            has_more: false,
            people,
        })
    }

    async fn emoji_list(&self) -> slack_api::Result<slack_api::EmojiList> {
        Ok(slack_api::EmojiList {
            emoji: self
                .emoji
                .list()
                .into_iter()
                .map(|(n, v)| (n, v.into()))
                .collect(),
        })
    }

    async fn emoji_add(
        &self,
        name: &str,
        what: &crate::NewEmoji,
    ) -> slack_api::Result<slack_api::EmojiValue> {
        self.emoji.add(name, what)
    }

    async fn get_media(
        &self,
        url: &str,
        _max_bytes: usize,
    ) -> Result<slack_api::Media, slack_api::MediaError> {
        self.media_bytes(url)
    }

    async fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        reply_broadcast: bool,
    ) -> slack_api::Result<Message> {
        self.post(
            channel,
            text,
            thread_ts,
            reply_broadcast,
            Vec::new(),
            Vec::new(),
        )
    }

    async fn update_message(&self, channel: &str, ts: &str, text: &str) -> slack_api::Result<()> {
        self.change(channel, ts, |m| {
            m.text = text.into();
            m.edited = true;
            m.rich_text.clear();
        })
    }

    /// Slack derives the text from the blocks: here their mrkdwn.
    async fn post_blocks(
        &self,
        channel: &str,
        blocks: &[slack_api::RichTextBlock],
        client_msg_id: &str,
        thread_ts: Option<&str>,
        broadcast: bool,
    ) -> slack_api::Result<slack_api::PostedMessage> {
        self.post_gifs(channel, blocks, &[], client_msg_id, thread_ts, broadcast)
            .await
    }

    async fn gifs(&self, query: &str) -> slack_api::Result<Vec<slack_api::Gif>> {
        Ok(content::gifs(query))
    }

    async fn gif_picker_allowed(&self, _: &str, _: bool) -> slack_api::Result<bool> {
        Ok(true)
    }

    async fn post_gifs(
        &self,
        channel: &str,
        blocks: &[slack_api::RichTextBlock],
        gifs: &[slack_api::Gif],
        client_msg_id: &str,
        thread_ts: Option<&str>,
        broadcast: bool,
    ) -> slack_api::Result<slack_api::PostedMessage> {
        let text = crate::Doc::from_blocks(blocks).to_mrkdwn();
        let rich = crate::compose::rich_values(blocks);
        let attachments = gifs.iter().map(crate::gifs::attachment).collect();
        let mut message = self.post(channel, &text, thread_ts, broadcast, rich, attachments)?;
        message.client_msg_id = Some(client_msg_id.into());
        Ok(slack_api::PostedMessage {
            channel: channel.into(),
            ts: message.ts.clone(),
            message,
        })
    }

    async fn update_blocks(
        &self,
        channel: &str,
        ts: &str,
        blocks: &[slack_api::RichTextBlock],
    ) -> slack_api::Result<()> {
        let text = crate::Doc::from_blocks(blocks).to_mrkdwn();
        self.change(channel, ts, |m| {
            m.text = text;
            m.edited = true;
            m.rich_text = crate::compose::rich_values(blocks);
        })
    }

    async fn schedule_blocks(
        &self,
        channel: &str,
        post_at: i64,
        blocks: &[slack_api::RichTextBlock],
        _: Option<&str>,
    ) -> slack_api::Result<slack_api::ScheduledMessage> {
        let text = crate::Doc::from_blocks(blocks).to_mrkdwn();
        Ok(self
            .scheduled
            .schedule(channel, post_at, &text, blocks.to_vec()))
    }

    async fn delete_message(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.write(|s| s.delete_message(channel, ts))
    }

    async fn get_upload_url(
        &self,
        filename: &str,
        length: u64,
        alt_txt: Option<&str>,
    ) -> slack_api::Result<slack_api::UploadSlot> {
        Ok(self.upload_slot(filename, length, None, alt_txt))
    }

    async fn get_snippet_upload_url(
        &self,
        filename: &str,
        length: u64,
        snippet_type: Option<&str>,
    ) -> slack_api::Result<slack_api::UploadSlot> {
        Ok(self.upload_slot(filename, length, snippet_type, None))
    }

    async fn upload_bytes<R: tokio::io::AsyncRead + Send + 'static>(
        &self,
        slot: &slack_api::UploadSlot,
        reader: R,
        length: u64,
        progress: impl Fn(u64) + Send + Sync + 'static,
    ) -> slack_api::Result<()> {
        self.upload_paced(slot, reader, length, progress).await
    }

    async fn complete_upload(
        &self,
        files: &[(String, String)],
        channel: Option<&str>,
        thread_ts: Option<&str>,
        initial_comment: Option<&str>,
    ) -> slack_api::Result<slack_api::CompletedUpload> {
        self.upload_complete(files, channel, thread_ts, initial_comment)
    }

    async fn share_files(&self, args: slack_api::FilesShare) -> slack_api::Result<String> {
        self.upload_share(&args)
    }

    async fn delete_file(&self, file_id: &str) -> slack_api::Result<()> {
        self.upload_delete(file_id)
    }

    async fn chat_delete_attachment(
        &self,
        channel: &str,
        ts: &str,
        attachment_id: i64,
    ) -> slack_api::Result<()> {
        self.change(channel, ts, |m| {
            crate::sync::remove_attachment(&mut m.attachments, attachment_id);
        })
    }

    async fn chat_schedule_message(
        &self,
        channel: &str,
        post_at: i64,
        text: &str,
        _: Option<&str>,
    ) -> slack_api::Result<slack_api::ScheduledMessage> {
        Ok(self.scheduled.schedule(channel, post_at, text, Vec::new()))
    }
    async fn chat_scheduled_list(
        &self,
        _: Option<&str>,
    ) -> slack_api::Result<(Vec<slack_api::ScheduledMessage>, Option<String>)> {
        super::lag().await;
        Ok((self.scheduled.list(), None))
    }
    async fn chat_delete_scheduled(&self, channel: &str, id: &str) -> slack_api::Result<()> {
        self.scheduled.delete(channel, id)
    }

    async fn mark(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.mark_read(channel, ts)
    }

    async fn add_reaction(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        self.react_add(channel, ts, name)
    }

    async fn remove_reaction(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        self.react_remove(channel, ts, name)
    }

    async fn auth_test(&self) -> slack_api::Result<AuthTest> {
        Ok(AuthTest {
            user_id: self.p.self_id().into(),
            team_id: self.p.team_id.into(),
            team: self.p.name.into(),
            // Not a Slack host: sync keeps no API base for it.
            url: "https://demo.invalid/".parse().expect("demo url"),
            user: Some("you".into()),
        })
    }

    async fn user_boot(&self) -> slack_api::Result<slack_api::UserBoot> {
        self.boot()
    }

    async fn counts(&self) -> slack_api::Result<Counts> {
        self.conv_counts()
    }

    async fn conversation_history(
        &self,
        channel: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        // The cursor is the oldest ts of the page before.
        self.page(channel, cursor, limit)
    }

    async fn user_info(&self, user: &str) -> slack_api::Result<slack_api::User> {
        let found = self.read(|s| s.users(&[user.to_string()]))?;
        found
            .into_iter()
            .next()
            .map(api_user)
            .ok_or_else(|| slack_api::Error::Slack {
                code: "user_not_found".into(),
            })
    }

    async fn history_range(
        &self,
        channel: &str,
        oldest: Option<&str>,
        latest: Option<&str>,
        inclusive: bool,
        limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        match (oldest, latest, inclusive) {
            // Older pages, the common case: no full scan.
            (None, Some(latest), false) => self.page(channel, Some(latest), limit),
            _ => self.range(channel, oldest, latest, inclusive, limit),
        }
    }

    async fn replies(
        &self,
        channel: &str,
        ts: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> slack_api::Result<HistoryPage> {
        self.reply_page(channel, ts, limit, cursor)
    }
}
