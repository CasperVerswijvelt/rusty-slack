//! [`DemoSource`]: the in-memory demo Slack, its simulated events and the ticker.

use super::slack::range_page;
use super::*;

pub(crate) struct DemoSource {
    pub(super) p: &'static Profile,
    pub(super) store: Mutex<Store>,
    /// The ts of the last message written here: each new one is later.
    pub(super) last_ts: Mutex<(i64, u32)>,
    /// Simulated events every [`Profile::tick`] (D23).
    pub(super) live: bool,
    pub(super) sim: Mutex<Sim>,
    /// Reads search dates.
    pub(super) tz: Tz,
    /// Pinned messages as (conversation, ts).
    pub(super) pins: HashSet<(String, String)>,
    /// What search scans, built at the first search; every store write drops it.
    pub(super) search_index: Mutex<Option<Arc<super::search::Index>>>,
    pub(super) sections: super::sections::DemoSections,
    pub(super) views: super::views::DemoViews,
    pub(super) activity: super::activity::DemoActivity,
    pub(super) saved: super::saved::DemoSaved,
    pub(super) channels: super::channels::DemoChannels,
    pub(super) uploads: super::uploads::DemoUploads,
    pub(super) emoji: super::emoji::DemoEmoji,
    pub(super) pin_state: super::pins::DemoPins,
    pub(super) details: super::details::DemoDetails,
    pub(super) scheduled: super::scheduled::DemoScheduled,
    pub(super) notify: super::notify::DemoNotify,
    pub(super) dialogs: super::dialogs::DemoDialogs,
    pub(super) people: super::people::DemoPeople,
    /// You set yourself as away.
    pub(super) away: AtomicBool,
}

/// The simulated event sequence: seeded, so every run emits the same one.
pub(super) struct Sim {
    /// Where events go: the realtime stream the core asked for.
    pub(super) tx: Option<UnboundedSender<GatewayEvent>>,
    rng: Rng,
    step: usize,
    /// Messages in other conversations so far: every third mentions you or is in a DM.
    elsewhere: usize,
    /// Thread replies so far: every fourth is also sent to the channel.
    replies: usize,
    /// People who joined #announcements so far.
    arrived: usize,
    /// What the core sent over the "gateway"; drained at each tick.
    pub(super) frames: Option<UnboundedReceiver<OutFrame>>,
    /// Each user's presence, by index in [`Profile::users`].
    pub(super) presence: Vec<Presence>,
    /// The (conversation, user) announced as typing, who writes the next message there.
    planned: Option<(String, String)>,
}

/// How long before a message in the open conversation its author is shown typing.
pub(super) const TYPING_LEAD: Duration = Duration::from_secs(2);

/// The demo's starting presence: you active, every second other user away. Kept outside the
/// generated data, so the pinned main demo stays as it is.
pub(super) fn start_presence(p: &Profile) -> Vec<Presence> {
    (0..p.users.len())
        .map(|n| {
            if n > 0 && n % 2 == 0 {
                Presence::Away
            } else {
                Presence::Active
            }
        })
        .collect()
}

impl DemoSource {
    pub fn new(data: &Data, live: bool, tz: Tz) -> Self {
        let store = Store::open_in_memory().expect("in-memory SQLite");
        fill(&store, data).expect("demo data");
        let src = DemoSource {
            p: data.profile,
            store: Mutex::new(store),
            last_ts: Mutex::new((0, 0)),
            live,
            sim: Mutex::new(Sim {
                tx: None,
                rng: Rng(data.profile.sim_seed),
                step: 0,
                elsewhere: 0,
                replies: 0,
                arrived: 0,
                frames: None,
                presence: start_presence(data.profile),
                planned: None,
            }),
            tz,
            pins: super::search::pinned(data),
            search_index: Mutex::default(),
            sections: super::sections::DemoSections::new(data.profile.team_id),
            views: Default::default(),
            activity: Default::default(),
            saved: super::saved::DemoSaved::new(live),
            channels: Default::default(),
            uploads: Default::default(),
            emoji: Default::default(),
            pin_state: super::pins::DemoPins::new(data),
            details: Default::default(),
            scheduled: super::scheduled::DemoScheduled::new(data),
            notify: super::notify::DemoNotify::new(data.profile),
            dialogs: Default::default(),
            people: Default::default(),
            away: Default::default(),
        };
        src.pin_state.mark(&src);
        src
    }

    /// Records the demo's scheduled messages in `cache` as top level, as if scheduled here, so
    /// they can be edited.
    pub(crate) fn remember_scheduled(&self, cache: &Store) -> slack_store::Result<()> {
        for m in self.scheduled.list() {
            cache.put_scheduled_thread(&m.id, &m.channel, "")?;
        }
        Ok(())
    }

    /// [`DemoSource::read`] for a call that changes the store.
    pub(super) fn write<T>(
        &self,
        f: impl FnOnce(&Store) -> slack_store::Result<T>,
    ) -> slack_api::Result<T> {
        let r = self.read(f);
        *self.search_index.lock().unwrap() = None;
        r
    }

    pub(super) fn read<T>(
        &self,
        f: impl FnOnce(&Store) -> slack_store::Result<T>,
    ) -> slack_api::Result<T> {
        f(&self.store.lock().unwrap()).map_err(|_| slack_api::Error::Slack {
            code: "demo_store".into(),
        })
    }

    /// Up to `limit` top-level messages before `before` (or the latest), newest first.
    pub(super) fn page(
        &self,
        channel: &str,
        before: Option<&str>,
        limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        self.read(|s| {
            let msgs = match before {
                Some(ts) => s.messages_before(channel, ts, limit as usize)?,
                None => s.latest_messages(channel, limit as usize)?,
            };
            let oldest = msgs.first().map(|m| m.ts.clone());
            let has_more = match &oldest {
                Some(ts) => !s.messages_before(channel, ts, 1)?.is_empty(),
                None => false,
            };
            Ok(HistoryPage {
                messages: msgs.into_iter().rev().map(api_message).collect(),
                has_more,
                next_cursor: oldest.filter(|_| has_more),
            })
        })
    }

    /// [`SlackSource::history_range`] over every top-level message of `channel`.
    pub(super) fn range(
        &self,
        channel: &str,
        oldest: Option<&str>,
        latest: Option<&str>,
        inclusive: bool,
        limit: u32,
    ) -> slack_api::Result<HistoryPage> {
        let all = self.read(|s| s.latest_messages(channel, usize::MAX))?;
        let page = range_page(all, oldest, latest, inclusive, limit as usize);
        Ok(HistoryPage {
            messages: page.0.into_iter().rev().map(api_message).collect(),
            has_more: page.1,
            next_cursor: None,
        })
    }

    pub(super) fn convs(&self) -> slack_api::Result<Vec<ConversationRecord>> {
        self.read(Store::conversations)
    }

    /// A ts for a new message: now, and later than any message written before.
    pub(super) fn next_ts(&self) -> String {
        let now = Utc::now();
        let mut last = self.last_ts.lock().unwrap();
        let now = (now.timestamp(), now.timestamp_subsec_micros());
        *last = if now > *last {
            now
        } else if last.1 < 999_999 {
            (last.0, last.1 + 1)
        } else {
            (last.0 + 1, 0)
        };
        format!("{}.{:06}", last.0, last.1)
    }

    /// Changes message `ts` of `channel` in the demo store.
    pub(super) fn change(
        &self,
        channel: &str,
        ts: &str,
        f: impl FnOnce(&mut MessageRecord),
    ) -> slack_api::Result<()> {
        let found = self.read(|s| s.thread_messages(channel, ts))?;
        let mut m =
            found
                .into_iter()
                .find(|m| m.ts == ts)
                .ok_or_else(|| slack_api::Error::Slack {
                    code: "message_not_found".into(),
                })?;
        f(&mut m);
        self.write(|s| s.put_messages(channel, &[m]))
    }
}

impl DemoSource {
    /// A reply `ts` by `user` joins the thread of `root`.
    pub(super) fn add_reply(
        &self,
        channel: &str,
        root: &str,
        ts: &str,
        user: Option<&str>,
    ) -> slack_api::Result<()> {
        self.change(channel, root, |p| {
            join(&mut p.reply_users, user);
            p.reply_count += 1;
            p.thread_ts = Some(root.into());
            p.latest_reply = Some(ts.into());
        })
    }

    /// The conversations that can get a message: an archived one is quiet.
    fn live_convs(&self) -> Vec<ConversationRecord> {
        let mut all = self.convs().unwrap_or_default();
        all.retain(|c| !self.archived_demo(&c.id));
        all
    }

    /// Where most events land: the `open` conversation when it is one of `all`, else the
    /// persona's own, else any.
    fn busy<'a>(&self, all: &'a [ConversationRecord], open: Option<&str>) -> Option<&'a str> {
        let find = |id: &str| all.iter().find(|c| c.id == id);
        let found = open.and_then(find).or_else(|| find(self.p.open));
        found.or(all.first()).map(|c| c.id.as_str())
    }

    /// Emits the next simulated event, `open` being the open conversation. The event goes to
    /// the realtime stream, the same way a gateway event does; the demo store takes it too, so
    /// a refetch agrees. Nothing happens before the core asked for the stream.
    pub(super) fn tick(&self, open: Option<&str>) {
        let mut sim = self.sim.lock().unwrap();
        let Some(tx) = sim.tx.clone() else { return };
        if let Some(frames) = sim.frames.as_mut() {
            while frames.try_recv().is_ok() {}
        }
        let all = self.live_convs();
        let Some(open) = self.busy(&all, open) else {
            return;
        };
        // In #announcements someone joins, and the sequence of the others stays as it was.
        if open == super::channels::ANNOUNCEMENTS {
            let who = super::channels::ARRIVING;
            let user = who[sim.arrived % who.len()];
            sim.arrived += 1;
            let line = super::channels::membership_line(open, self.next_ts(), user, true);
            if self
                .write(|s| s.put_messages(open, std::slice::from_ref(&line)))
                .is_ok()
            {
                let _ = tx.send(GatewayEvent::Event(Event::Message {
                    channel: open.into(),
                    message: api_message(line),
                }));
            }
            return;
        }
        // The channels `demo_channels` adds stay out of the pools: the sequence stays as it was.
        let convs: Vec<ConversationRecord> = all
            .iter()
            .filter(|c| !super::channels::added(&c.id))
            .cloned()
            .collect();
        let step = sim.step;
        sim.step += 1;
        // Someone's presence flips, each other user in turn.
        let who = 1 + step % (self.p.users.len() - 1);
        let flipped = match sim.presence[who] {
            Presence::Active => Presence::Away,
            Presence::Away => Presence::Active,
        };
        sim.presence[who] = flipped;
        let _ = tx.send(GatewayEvent::Event(Event::PresenceChange {
            users: vec![self.p.users[who].0.into()],
            presence: flipped,
        }));
        let event = match step % 5 {
            0 => self.elsewhere(&mut sim, &convs, open),
            2 => self.reaction(&mut sim, open),
            3 => self.edit(&mut sim, open),
            4 => self.thread_reply(&mut sim, &convs, open),
            _ => None,
        };
        // A step with nothing to act on (no message to edit) falls back to a plain message, in
        // the conversation its author was shown typing in, even when another opened since.
        let target = sim
            .planned
            .as_ref()
            .map_or(open, |p| p.0.as_str())
            .to_owned();
        let event = event.or_else(|| {
            let conv = all.iter().find(|c| c.id == target)?;
            self.new_message(&mut sim, conv, None, None)
        });
        sim.planned = None;
        if let Some(e) = event {
            let _ = tx.send(GatewayEvent::Event(e));
        }
    }

    /// The link drops, `count` messages reach `open` meanwhile, and it is back.
    pub(super) fn miss(&self, open: Option<&str>, count: usize) {
        let mut sim = self.sim.lock().unwrap();
        let Some(tx) = sim.tx.clone() else { return };
        let _ = tx.send(GatewayEvent::Disconnected {
            retry_in: Duration::ZERO,
        });
        let convs = self.convs().unwrap_or_default();
        if let Some(conv) = convs.iter().find(|c| Some(c.id.as_str()) == open) {
            for _ in 0..count {
                self.new_message(&mut sim, conv, None, None);
            }
        }
        let _ = tx.send(GatewayEvent::Connected);
    }

    /// Sends `event` over the "gateway".
    pub(super) fn emit(&self, event: Event) {
        if let Some(tx) = &self.sim.lock().unwrap().tx {
            let _ = tx.send(GatewayEvent::Event(event));
        }
    }

    /// Live only, [`TYPING_LEAD`] before a tick: when that tick writes a message in the open
    /// conversation, its author starts typing there now.
    pub(super) fn typing_ahead(&self, open: Option<&str>) {
        let mut sim = self.sim.lock().unwrap();
        sim.planned = None;
        let Some(tx) = sim.tx.clone() else { return };
        // The step whose event is a plain message in the open conversation.
        if sim.step % 5 != 1 {
            return;
        }
        let convs = self.live_convs();
        let Some(open) = self.busy(&convs, open) else {
            return;
        };
        let Some(conv) = convs.iter().find(|c| c.id == open) else {
            return;
        };
        let user = self.other_user(&mut sim.rng, conv);
        sim.planned = Some((conv.id.clone(), user.clone()));
        let _ = tx.send(GatewayEvent::Event(Event::UserTyping {
            channel: conv.id.clone(),
            user,
            thread_ts: None,
        }));
    }

    /// A message in a conversation that is not open: every third mentions you or is in a DM.
    fn elsewhere(&self, sim: &mut Sim, convs: &[ConversationRecord], open: &str) -> Option<Event> {
        let n = sim.elsewhere;
        sim.elsewhere += 1;
        let others = || convs.iter().filter(|c| c.id != open);
        let (kind, mention) = match (n % 3, (n / 3) % 2) {
            (2, 1) => (ConversationKind::Im, false),
            (2, _) => (ConversationKind::Channel, true),
            _ => (ConversationKind::Channel, false),
        };
        let pool: Vec<_> = others().filter(|c| c.kind == kind).collect();
        let pool = if pool.is_empty() {
            others().collect()
        } else {
            pool
        };
        let conv = *pool.get(sim.rng.below(pool.len().max(1) as u64) as usize)?;
        let text = self.pool_text(&mut sim.rng);
        let text = if mention {
            format!("<@{}> {text}", self.p.self_id())
        } else {
            text
        };
        self.new_message(sim, conv, Some(text), None)
    }

    /// A message by someone else in `conv`, or a reply when `thread` is `(root, broadcast)`.
    fn new_message(
        &self,
        sim: &mut Sim,
        conv: &ConversationRecord,
        text: Option<String>,
        thread: Option<(&str, bool)>,
    ) -> Option<Event> {
        let user = match sim.planned.take() {
            Some((c, u)) if c == conv.id && thread.is_none() => u,
            _ => self.other_user(&mut sim.rng, conv),
        };
        let rec = MessageRecord {
            root: None,
            channel: conv.id.clone(),
            ts: self.next_ts(),
            user: Some(user),
            text: text.unwrap_or_else(|| self.pool_text(&mut sim.rng)),
            edited: false,
            reply_count: 0,
            subtype: thread.filter(|t| t.1).map(|_| BROADCAST.into()),
            author_name: None,
            bot_id: None,
            app_id: None,
            bot: None,
            thread_ts: thread.map(|t| t.0.into()),
            latest_reply: None,
            reply_users: Vec::new(),
            reactions: Vec::new(),
            files: Vec::new(),
            files_deleted: false,
            attachments: Vec::new(),
            blocks: Vec::new(),
            pinned_to: Vec::new(),
            rich_text: Vec::new(),
        };
        self.write(|s| s.put_messages(&conv.id, std::slice::from_ref(&rec)))
            .ok()?;
        if let Some((root, _)) = thread {
            self.add_reply(&conv.id, root, &rec.ts, rec.user.as_deref())
                .ok()?;
        }
        // The sidebar counts it as the core does (D8), unless it is only in a thread.
        if thread.is_none_or(|t| t.1) {
            let mut c = conv.clone();
            c.latest_ts = Some(rec.ts.clone());
            c.unread = true;
            if c.kind != ConversationKind::Channel || mentions(&rec.text, self.p.self_id()) {
                c.mentions += 1;
            }
            self.write(|s| s.put_conversations(&[c])).ok()?;
        }
        Some(Event::Message {
            channel: conv.id.clone(),
            message: api_message(rec),
        })
    }

    /// Some of the newest top-level messages of `channel`.
    fn recent(&self, channel: &str) -> Vec<MessageRecord> {
        self.read(|s| s.latest_messages(channel, 8))
            .unwrap_or_default()
    }

    /// A reaction by another user on a recent message of the open conversation.
    fn reaction(&self, sim: &mut Sim, open: &str) -> Option<Event> {
        let recent = self.recent(open);
        let m = recent.get(sim.rng.below(recent.len().max(1) as u64) as usize)?;
        let reactions = self.p.reactions;
        let name = reactions[sim.rng.below(reactions.len() as u64) as usize].0;
        let had: &[String] = m
            .reactions
            .iter()
            .find(|r| r.name == name)
            .map_or(&[], |r| &r.users);
        let users = self.p.users;
        let others = users.len() - 1;
        let first = sim.rng.below(others as u64) as usize;
        let user = (0..others)
            .map(|k| users[1 + (first + k) % others].0)
            .find(|u| !had.iter().any(|h| h == u))?;
        self.change(open, &m.ts, |m| {
            match m.reactions.iter_mut().find(|r| r.name == name) {
                Some(r) => {
                    r.users.push(user.into());
                    r.count += 1;
                }
                None => m.reactions.push(reaction(name, &[user])),
            }
        })
        .ok()?;
        Some(Event::ReactionAdded {
            channel: open.into(),
            ts: m.ts.clone(),
            name: name.into(),
            user: user.into(),
        })
    }

    /// Someone else edits their message in the open conversation.
    fn edit(&self, sim: &mut Sim, open: &str) -> Option<Event> {
        let theirs: Vec<_> = self
            .recent(open)
            .into_iter()
            .filter(|m| m.user.as_deref().is_some_and(|u| u != self.p.self_id()))
            .collect();
        let mut m = theirs
            .get(sim.rng.below(theirs.len().max(1) as u64) as usize)?
            .clone();
        let old = m.text.clone();
        while m.text == old {
            m.text = self.pool_text(&mut sim.rng);
        }
        m.edited = true;
        self.write(|s| s.put_messages(open, std::slice::from_ref(&m)))
            .ok()?;
        Some(Event::MessageChanged {
            channel: open.into(),
            message: api_message(m),
        })
    }

    /// A reply by someone else in a demo thread, of the open conversation or else
    /// [`Profile::threads`].
    /// Every fourth is also sent to the channel.
    fn thread_reply(
        &self,
        sim: &mut Sim,
        convs: &[ConversationRecord],
        open: &str,
    ) -> Option<Event> {
        let parents = |channel: &str| -> Vec<MessageRecord> {
            self.read(|s| s.latest_messages(channel, 400))
                .unwrap_or_default()
                .into_iter()
                .filter(|m| m.reply_count > 0)
                .collect()
        };
        let mut channel = open;
        let mut found = parents(channel);
        if found.is_empty() {
            channel = self.p.threads;
            found = parents(channel);
        }
        let root = found.get(sim.rng.below(found.len().max(1) as u64) as usize)?;
        let conv = convs.iter().find(|c| c.id == channel)?;
        let broadcast = sim.replies % 4 == 3;
        sim.replies += 1;
        self.new_message(sim, conv, None, Some((&root.ts, broadcast)))
    }

    /// A text from the workspace's pool.
    fn pool_text(&self, rng: &mut Rng) -> String {
        self.p.texts[rng.below(self.p.texts.len() as u64) as usize].to_string()
    }

    /// A demo user other than you who can write in `conv`.
    fn other_user(&self, rng: &mut Rng, conv: &ConversationRecord) -> String {
        let who: Vec<&str> = match (&conv.dm_peer, conv.kind) {
            (Some(peer), _) => vec![peer.as_str()],
            (None, ConversationKind::Mpim) => {
                conv.mpim_members.iter().map(String::as_str).collect()
            }
            _ => self.p.users[1..].iter().map(|u| u.0).collect(),
        };
        who[rng.below(who.len() as u64) as usize].to_string()
    }
}

/// Emits a simulated event every [`SlackSource::demo_tick_every`] until the user signs out.
pub(crate) async fn ticker<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>) {
    let mut stop = ctx.stop.subscribe();
    let every = ctx.source.demo_tick_every();
    let lead = TYPING_LEAD.min(every / 2);
    loop {
        tokio::select! {
            _ = tokio::time::sleep(every - lead) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
        let open = ctx.model.lock().unwrap().open.selected.clone();
        ctx.source.demo_typing(open.as_deref());
        tokio::select! {
            _ = tokio::time::sleep(lead) => {}
            _ = stop.wait_for(|s| *s) => return,
        }
        let open = ctx.model.lock().unwrap().open.selected.clone();
        ctx.source.demo_tick(open.as_deref());
    }
}
