//! [`DemoSource`] as a [`SlackSource`], and the conversions to API types.

use super::decorate::emoji_pairs;
use super::*;

pub(crate) fn api_message(m: MessageRecord) -> Message {
    Message {
        ts: m.ts,
        user: m.user,
        text: m.text,
        edited: m.edited,
        reply_count: m.reply_count,
        thread_ts: m.thread_ts,
        latest_reply: m.latest_reply,
        subtype: m.subtype,
        bot_id: None,
        username: m.author_name,
        reactions: m
            .reactions
            .into_iter()
            .map(|r| slack_api::Reaction {
                name: r.name,
                count: r.count,
                users: r.users,
            })
            .collect(),
        files: Some(m.files.into_iter().map(api_file).collect()),
        attachments: Some(super::links::api_attachments(m.attachments)),
        blocks: Some(super::links::api_blocks(m.blocks)),
        pinned_to: m.pinned_to,
    }
}

pub(crate) fn api_file(f: FileRecord) -> slack_api::File {
    let thumb = |size: u32| f.thumbs.iter().find(|t| t.size == size).cloned();
    let (t360, t480, t720) = (thumb(360), thumb(480), thumb(720));
    slack_api::File {
        thumb_360_w: t360.as_ref().and_then(|t| t.w),
        thumb_360_h: t360.as_ref().and_then(|t| t.h),
        thumb_360: t360.map(|t| t.url),
        thumb_480_w: t480.as_ref().and_then(|t| t.w),
        thumb_480_h: t480.as_ref().and_then(|t| t.h),
        thumb_480: t480.map(|t| t.url),
        thumb_720_w: t720.as_ref().and_then(|t| t.w),
        thumb_720_h: t720.as_ref().and_then(|t| t.h),
        thumb_720: t720.map(|t| t.url),
        id: f.id,
        name: f.name,
        title: f.title,
        mimetype: f.mimetype,
        filetype: f.filetype,
        size: f.size,
        url_private: f.url_private,
        url_private_download: f.url_private_download,
        original_w: f.original_w,
        original_h: f.original_h,
    }
}

pub(super) fn api_user(u: UserRecord) -> slack_api::User {
    let some = |s: String| Some(s).filter(|s| !s.is_empty());
    slack_api::User {
        id: u.id,
        name: u.name,
        real_name: some(u.real_name),
        display_name: some(u.display_name),
        is_bot: u.is_bot,
        deleted: u.deleted,
        avatar_url: u.avatar_url,
        title: u.title,
        tz: u.tz,
        tz_offset: u.tz_offset,
        status_text: u.status_text,
        status_emoji: u.status_emoji,
        status_expiration: u.status_expiration,
        image_192: u.image_192,
    }
}

pub(super) fn api_conv(c: ConversationRecord, self_id: &str) -> Conversation {
    let kind = match c.kind {
        ConversationKind::Channel => slack_api::ConversationKind::Channel,
        ConversationKind::Im => slack_api::ConversationKind::Im,
        ConversationKind::Mpim => slack_api::ConversationKind::Mpim,
    };
    let mut members = c.mpim_members;
    if kind == slack_api::ConversationKind::Mpim {
        members.push(self_id.into());
    }
    Conversation {
        id: c.id,
        name: c.name,
        kind,
        is_private: c.is_private,
        is_archived: false,
        is_member: true,
        is_open: Some(true),
        user: c.dm_peer,
        members,
        latest: c.latest_ts,
        last_read: c.last_read,
    }
}

/// Writes apply to the demo store only (D23): nothing leaves the process.
impl SlackSource for DemoSource {
    fn realtime(&self, _team_id: &str) -> Option<Realtime> {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        // Connected at once: no "Connecting" banner.
        let _ = tx.send(GatewayEvent::Connected);
        let (sender, frames) = GatewaySender::recording();
        let mut sim = self.sim.lock().unwrap();
        // Everyone's presence, sent up front as Slack answers the `presence_query` (the demo
        // drops outgoing frames, so it cannot wait for the query).
        for p in [Presence::Active, Presence::Away] {
            let users = self
                .p
                .users
                .iter()
                .zip(&sim.presence)
                .filter(|(_, q)| **q == p)
                .map(|(u, _)| u.0.to_string())
                .collect();
            let _ = tx.send(GatewayEvent::Event(Event::PresenceChange {
                users,
                presence: p,
            }));
        }
        for (user, presence) in super::channels::dm_peers_presence() {
            let _ = tx.send(GatewayEvent::Event(Event::PresenceChange {
                users: vec![user.into()],
                presence,
            }));
        }
        sim.tx = Some(tx);
        sim.frames = Some(frames);
        Some(Realtime::from_channel(rx).with_sender(sender))
    }

    fn demo_live(&self) -> bool {
        self.live
    }

    fn demo_tick(&self, open: Option<&str>) {
        self.tick(open);
    }

    fn demo_typing(&self, open: Option<&str>) {
        self.typing_ahead(open);
    }

    fn demo_tick_every(&self) -> Duration {
        self.p.tick
    }

    async fn channel_sections(
        &self,
        _: Option<&str>,
    ) -> slack_api::Result<slack_api::SectionsPage> {
        Ok(self.sections.page())
    }
    async fn create_section(&self, name: &str) -> slack_api::Result<String> {
        Ok(self.sections.create(name))
    }
    async fn rename_section(&self, id: &str, name: &str, _: &str) -> slack_api::Result<()> {
        self.sections.rename(id, name);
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
    async fn prefs_set(&self, _: &str, _: &str) -> slack_api::Result<()> {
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
    async fn saved_list(&self, _: Option<&str>) -> slack_api::Result<slack_api::SavedPage> {
        self.read(|s| self.saved.list(s, self.p.self_id(), self.tz))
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
        _: Option<&str>,
        _: u32,
    ) -> slack_api::Result<slack_api::ChannelsPage> {
        let channels = self.channels.list(&self.store.lock().unwrap())?;
        Ok(slack_api::ChannelsPage {
            channels,
            next_cursor: None,
        })
    }
    async fn join(&self, channel: &str) -> slack_api::Result<slack_api::ChannelInfo> {
        self.channels.join(&self.store.lock().unwrap(), channel)
    }
    async fn leave(&self, channel: &str) -> slack_api::Result<()> {
        self.channels.leave(&self.store.lock().unwrap(), channel)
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
    /// Kept in the demo's own user record, so a refetch of you shows it too.
    async fn users_profile_set_status(
        &self,
        text: &str,
        emoji: &str,
        expiration: i64,
    ) -> slack_api::Result<()> {
        let store = self.store.lock().unwrap();
        let fail = |_| slack_api::Error::Slack {
            code: "demo_store".into(),
        };
        let me = store
            .users(&[self.p.self_id().to_string()])
            .map_err(fail)?
            .pop()
            .ok_or(slack_api::Error::InvalidAuth)?;
        store
            .put_users(&[UserRecord {
                status_text: Some(text.into()),
                status_emoji: Some(emoji.into()),
                status_expiration: Some(expiration),
                ..me
            }])
            .map_err(fail)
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
        self.pin_state.list(self, channel)
    }
    async fn bookmarks_list(&self, channel: &str) -> slack_api::Result<Vec<slack_api::Bookmark>> {
        Ok(self.pin_state.bookmarks(channel))
    }
    async fn bookmarks_add(
        &self,
        channel: &str,
        title: &str,
        link: &str,
        emoji: Option<&str>,
    ) -> slack_api::Result<Option<slack_api::Bookmark>> {
        Ok(Some(
            self.pin_state.add_bookmark(channel, title, link, emoji),
        ))
    }
    async fn users_prefs_get(
        &self,
        _: &[&str],
    ) -> slack_api::Result<serde_json::Map<String, serde_json::Value>> {
        Ok(self.prefs())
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
    async fn files_list(&self, _: u32, _: u32) -> slack_api::Result<slack_api::FilesPage> {
        self.read(|s| super::saved::files(s, api_file))
    }

    async fn search(&self, api_query: &str, page: u32) -> slack_api::Result<slack_api::SearchPage> {
        let cached = self.search_index.lock().unwrap().clone();
        let index = match cached {
            Some(index) => index,
            None => {
                let index = Arc::new(self.read(|s| super::search::Index::build(s, self.p))?);
                *self.search_index.lock().unwrap() = Some(index.clone());
                index
            }
        };
        Ok(super::search::search(
            &index, &self.pins, api_query, page, self.tz,
        ))
    }

    async fn emoji_list(&self) -> slack_api::Result<slack_api::EmojiList> {
        Ok(slack_api::EmojiList {
            emoji: emoji_pairs()
                .into_iter()
                .map(|(n, v)| (n, v.into()))
                .collect(),
        })
    }

    async fn get_media(
        &self,
        url: &str,
        _max_bytes: usize,
    ) -> Result<slack_api::Media, slack_api::MediaError> {
        if let Some(bytes) = self.uploads.bytes(url) {
            return Ok(slack_api::Media {
                bytes,
                content_type: Some("image/png".into()),
            });
        }
        let (bytes, content_type) =
            super::media::generate(url).ok_or(slack_api::MediaError::Status(404))?;
        Ok(slack_api::Media {
            bytes,
            content_type: Some(content_type.into()),
        })
    }

    async fn post_message(
        &self,
        channel: &str,
        text: &str,
        thread_ts: Option<&str>,
        reply_broadcast: bool,
    ) -> slack_api::Result<Message> {
        let rec = MessageRecord {
            channel: channel.into(),
            ts: self.next_ts(),
            user: Some(self.p.self_id().into()),
            text: text.into(),
            edited: false,
            reply_count: 0,
            subtype: (thread_ts.is_some() && reply_broadcast).then(|| BROADCAST.into()),
            author_name: None,
            thread_ts: thread_ts.map(Into::into),
            latest_reply: None,
            reactions: Vec::new(),
            files: Vec::new(),
            attachments: Vec::new(),
            blocks: Vec::new(),
            pinned_to: Vec::new(),
        };
        self.write(|s| s.put_messages(channel, std::slice::from_ref(&rec)))?;
        if let Some(root) = thread_ts {
            self.add_reply(channel, root, &rec.ts)?;
        }
        Ok(api_message(rec))
    }

    async fn update_message(&self, channel: &str, ts: &str, text: &str) -> slack_api::Result<()> {
        self.change(channel, ts, |m| {
            m.text = text.into();
            m.edited = true;
        })
    }

    async fn delete_message(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        self.write(|s| s.delete_message(channel, ts))
    }

    async fn get_upload_url(
        &self,
        filename: &str,
        length: u64,
    ) -> slack_api::Result<slack_api::UploadSlot> {
        Ok(self.upload_slot(filename, length))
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
        channel: &str,
        thread_ts: Option<&str>,
        initial_comment: Option<&str>,
    ) -> slack_api::Result<slack_api::CompletedUpload> {
        self.upload_complete(files, channel, thread_ts, initial_comment)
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
        Ok(self.scheduled.schedule(channel, post_at, text))
    }
    async fn chat_scheduled_list(
        &self,
        _: Option<&str>,
    ) -> slack_api::Result<(Vec<slack_api::ScheduledMessage>, Option<String>)> {
        Ok((self.scheduled.list(), None))
    }
    async fn chat_delete_scheduled(&self, channel: &str, id: &str) -> slack_api::Result<()> {
        self.scheduled.delete(channel, id)
    }

    async fn mark(&self, channel: &str, ts: &str) -> slack_api::Result<()> {
        let Some(mut c) = self.convs()?.into_iter().find(|c| c.id == channel) else {
            return Err(slack_api::Error::Slack {
                code: "channel_not_found".into(),
            });
        };
        c.unread = false;
        c.mentions = 0;
        c.last_read = Some(ts.into());
        self.write(|s| s.put_conversations(&[c]))
    }

    async fn add_reaction(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        let me = self.p.self_id();
        self.change(channel, ts, |m| {
            match m.reactions.iter_mut().find(|r| r.name == name) {
                Some(r) if r.users.iter().any(|u| u == me) => {}
                Some(r) => {
                    r.users.push(me.into());
                    r.count += 1;
                }
                None => m.reactions.push(reaction(name, &[me])),
            }
        })
    }

    async fn remove_reaction(&self, channel: &str, ts: &str, name: &str) -> slack_api::Result<()> {
        let me = self.p.self_id();
        self.change(channel, ts, |m| {
            if let Some(r) = m.reactions.iter_mut().find(|r| r.name == name)
                && let Some(i) = r.users.iter().position(|u| u == me)
            {
                r.users.remove(i);
                r.count = r.count.saturating_sub(1);
            }
            m.reactions.retain(|r| r.count > 0);
        })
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
        let me = self.read(|s| s.users(&[self.p.self_id().to_string()]))?;
        let me = me
            .into_iter()
            .next()
            .map(api_user)
            .ok_or(slack_api::Error::InvalidAuth)?;
        let mut boot = slack_api::UserBoot {
            self_user: me,
            team: Team {
                id: self.p.team_id.into(),
                name: self.p.name.into(),
                domain: None,
                url: None,
                icon: Some(self.p.icon()),
            },
            channels: Vec::new(),
            ims: Vec::new(),
            mpims: Vec::new(),
            is_open: Vec::new(),
            muted: [(
                "muted_channels".to_string(),
                self.p.muted.iter().map(|id| id.to_string()).collect(),
            )]
            .into(),
            channel_sort: None,
        };
        for c in self
            .convs()?
            .into_iter()
            .map(|c| api_conv(c, self.p.self_id()))
        {
            match c.kind {
                slack_api::ConversationKind::Channel => boot.channels.push(c),
                slack_api::ConversationKind::Im => {
                    boot.is_open.push(c.id.clone());
                    boot.ims.push(c)
                }
                slack_api::ConversationKind::Mpim => {
                    boot.is_open.push(c.id.clone());
                    boot.mpims.push(c)
                }
            }
        }
        Ok(boot)
    }

    async fn counts(&self) -> slack_api::Result<Counts> {
        let mut counts = Counts {
            channels: Vec::new(),
            mpims: Vec::new(),
            ims: Vec::new(),
            threads: Default::default(),
        };
        for c in self.convs()? {
            let n = ConversationCounts {
                id: c.id,
                has_unreads: c.unread,
                mention_count: c.mentions,
                latest: c.latest_ts,
                last_read: c.last_read,
            };
            match c.kind {
                ConversationKind::Channel => counts.channels.push(n),
                ConversationKind::Im => counts.ims.push(n),
                ConversationKind::Mpim => counts.mpims.push(n),
            }
        }
        Ok(counts)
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
        let mut all = self.read(|s| s.thread_messages(channel, ts))?;
        let Some(at) = all.iter().position(|m| m.ts == ts) else {
            return Err(slack_api::Error::Slack {
                code: "thread_not_found".into(),
            });
        };
        let parent = all.remove(at);
        // The cursor is the index of the first reply of the page.
        let from: usize = cursor
            .and_then(|c| c.parse().ok())
            .unwrap_or(0)
            .min(all.len());
        let to = (from + limit.max(1) as usize).min(all.len());
        let has_more = to < all.len();
        let page = all.drain(from..to);
        Ok(HistoryPage {
            messages: std::iter::once(parent)
                .chain(page)
                .map(api_message)
                .collect(),
            has_more,
            next_cursor: has_more.then(|| to.to_string()),
        })
    }
}

/// The part of `all` (oldest first) a `conversations.history` range call returns, oldest
/// first, and whether more lie beyond it: the `limit` closest to `latest` when it is set, else
/// the `limit` closest to `oldest`. `newest_first`: always the `limit` closest to `latest` (or
/// the newest).
pub(super) fn range_page(
    all: Vec<MessageRecord>,
    oldest: Option<&str>,
    latest: Option<&str>,
    inclusive: bool,
    limit: usize,
    newest_first: bool,
) -> (Vec<MessageRecord>, bool) {
    use crate::view::ts_num;
    let after = |m: &MessageRecord, b: &str| {
        let (m, b) = (ts_num(&m.ts), ts_num(b));
        m > b || (inclusive && m == b)
    };
    let before = |m: &MessageRecord, b: &str| {
        let (m, b) = (ts_num(&m.ts), ts_num(b));
        m < b || (inclusive && m == b)
    };
    let mut inside: Vec<MessageRecord> = all
        .into_iter()
        .filter(|m| oldest.is_none_or(|o| after(m, o)) && latest.is_none_or(|l| before(m, l)))
        .collect();
    let more = inside.len() > limit;
    if newest_first || latest.is_some() || oldest.is_none() {
        inside.drain(..inside.len().saturating_sub(limit));
    } else {
        inside.truncate(limit);
    }
    (inside, more)
}
