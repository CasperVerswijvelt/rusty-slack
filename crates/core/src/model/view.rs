//! `Model` methods: view.

use super::*;
use crate::ConvView;
use crate::views::LaterTab;

impl Model {
    /// The view. Builds only the message rows that changed since the last call.
    pub fn view(&mut self, tz: chrono_tz::Tz) -> ViewState {
        self.users.tz = Some(tz);
        self.track_channel_names();
        self.settle_uses();
        self.show_wishes();
        let gen_now = (
            self.users.generation,
            self.channel_names.1,
            self.groups_gen,
            self.display_gen,
        );
        let (was, pills) = &mut self.pill_names;
        let only_users = (gen_now.0, was.1, was.2, was.3) == gen_now;
        let changed = self.users.changed_since(was.0).filter(|_| only_users);
        if let Some(changed) = changed {
            let changed = changed.into_iter().filter_map(|id| self.users.get(id));
            crate::PillNames::update(pills, changed, self.display.names);
            *was = gen_now;
        } else {
            let built = crate::PillNames::build(&self.users, &self.convs, self.display.names)
                .with_groups(&self.groups);
            self.pill_names = (gen_now, Arc::new(built));
        }
        crate::PillNames::set_time(&mut self.pill_names.1, tz, self.display.clock);
        let control_menu = self.menu_view();
        let dialog = self.dialog_view(tz);
        let view = self.view_data(tz);
        let side = self.side_data(tz);
        let channel_files = self.channel_files_view(tz);
        let (now, self_tz) = (crate::saved::now_secs(), self.self_tz(tz));
        let dnd_badge = self.dnd.active(now, self_tz);
        self.dnd_badge_shown = dnd_badge;
        let top_items = self.top_items();
        let names = Names::new(
            &self.users,
            &self.convs,
            &self.groups,
            &self.emoji,
            self.self_id.as_deref(),
            self.display,
        )
        .with_pins(&self.pins);
        let status = self.status_key(tz);
        let key = || RowKey {
            names: (self.users.generation, self.channel_names.1),
            emoji: self.emoji_gen,
            groups: self.groups_gen,
            self_id: self.self_id.clone(),
            tz,
            saved: self.views.saved.generation,
            status,
            pins: self.pins.generation,
            keywords: self.notify.keywords.clone(),
            display: self.display_gen,
            hidden_files: self.hidden_files.generation,
        };
        // A hidden conversation stays while open, until another opens.
        let selected = self.open.selected.as_deref();
        let closed = self.closed.ids();
        let mut sections = sidebar(&self.convs, &self.layout, selected, &closed, &names);
        let instant = chrono::DateTime::from_timestamp(now, 0).unwrap_or_default();
        let today = crate::day_chip::day_in(instant, tz);
        let peers: HashMap<&str, &str> = self
            .convs
            .iter()
            .filter(|c| c.kind == ConversationKind::Im)
            .filter_map(|c| Some((c.id.as_str(), c.dm_peer.as_deref()?)))
            .collect();
        let latest: HashMap<&str, &str> = self
            .convs
            .iter()
            .filter(|c| c.kind == ConversationKind::Mpim)
            .filter_map(|c| Some((c.id.as_str(), c.latest_ts.as_deref()?)))
            .collect();
        for s in &mut sections {
            for r in &mut s.rows {
                r.last_message = latest.get(r.id.as_str()).map_or_else(String::new, |ts| {
                    crate::view_sidebar::short_day(Some(ts), tz, today)
                });
                // A failed message is in the Drafts list too.
                r.has_draft = self.drafts.contains_key(&composer_key(&r.id, None))
                    || self
                        .local
                        .iter()
                        .any(|l| l.failed && l.rec.channel == r.id && l.rec.thread_ts.is_none());
                r.muted = self.is_muted(&r.id);
                // Muted: only mentions draw attention.
                r.unread &= !r.muted;
                let hide_muted = self.layout.hide_muted;
                r.out_of_sight = out_of_sight(
                    r,
                    selected,
                    s.collapsed,
                    s.effective_show,
                    hide_muted,
                    self.clock_end.map_or(now, |end| now.min(end)),
                );
                r.presence = peers
                    .get(r.id.as_str())
                    .and_then(|p| self.presence.get(*p))
                    .copied();
                if let Some(peer) = peers.get(r.id.as_str()) {
                    (r.vip, r.vip_can_change) = self.vip_marks(peer);
                }
                self.mark_general(r);
                r.a11y_label = r.read_label();
            }
        }
        self.vip.lift(&mut sections, &self.convs, selected);
        // The open conversation when the sidebar lacks it.
        let visiting = self
            .open
            .window
            .visiting
            .as_ref()
            .map(|v| channel_row(v, &names))
            .map(|mut r| {
                self.mark_general(&mut r);
                r
            });
        let row = |id: &str| -> Option<&ChannelRow> {
            sections
                .iter()
                .flat_map(|s| &s.rows)
                .chain(&visiting)
                .find(|r| r.id == id)
        };
        let channel_title = self
            .open
            .selected
            .as_deref()
            .and_then(row)
            .map(title)
            .unwrap_or_default();
        let ctx = RowContext {
            self_id: self.self_id.as_deref(),
            read_cursor: self.open.divider_cursor.as_deref(),
            saved: Some(self.views.saved.open()),
            uses: Some(&self.uses),
            texts: Some(&self.texts),
            hidden_files: Some(&self.hidden_files),
        };
        // A window that misses the latest messages has no newest message of yours to edit.
        let last_own_ts = (!self.open.window.newer)
            .then(|| last_own(&self.open.messages, ctx.self_id))
            .flatten();
        let channel_local = self
            .open
            .selected
            .as_deref()
            .map(|id| local_rows(&self.local, id, None))
            .unwrap_or_default();
        let messages =
            self.open
                .messages
                .channel_rows(&channel_local, &names, key(), ctx, &channel_title);
        let thread_key = key();
        let thread_bar = self
            .open
            .thread
            .as_ref()
            .and_then(|t| self.composer_bar(&t.channel));
        let thread = self.open.thread.as_mut().map(|t| {
            let conv = row(&t.channel);
            let local = local_rows(&self.local, &t.channel, Some(&t.root_ts));
            let label = conv.map(broadcast_label).unwrap_or_default();
            ThreadView {
                composer_bar: thread_bar,
                channel: t.channel.clone(),
                root_ts: t.root_ts.clone(),
                title: conv.map(title).unwrap_or_default(),
                // No "New" divider in a thread.
                rows: t.messages.rows(
                    &local,
                    &names,
                    thread_key,
                    RowContext {
                        read_cursor: None,
                        ..ctx
                    },
                ),
                broadcast_label: label.0,
                broadcast_target: label.1,
                last_own_ts: last_own(&t.messages, ctx.self_id),
                latest_ts: t.complete.then(|| newest_said(&t.messages)).flatten(),
            }
        });
        let pins = self
            .open
            .selected
            .as_deref()
            .filter(|c| self.pins.shown(c))
            .map(|c| {
                let ctx = RowContext {
                    read_cursor: None,
                    uses: None,
                    texts: None,
                    ..ctx
                };
                self.pin_rows.start(&key(), &names);
                let rows = self
                    .pins
                    .items(c)
                    .iter()
                    .filter_map(|item| {
                        // The loaded copy is the newest.
                        let loaded = self.open.messages.iter().find(|m| m.ts == item.ts);
                        let rec = loaded.or(item.rec.as_ref())?;
                        let id = (c.to_string(), item.ts.clone());
                        Some(self.pin_rows.row(id, rec, &names, tz, ctx))
                    })
                    .collect();
                self.pin_rows.finish();
                PinsView {
                    channel: c.to_string(),
                    rows,
                    status: self.pins.status(c),
                }
            });
        let bookmarks = match self.open.selected.as_deref() {
            Some(c) => self
                .bookmarks
                .rows(c, self.emoji_gen, |n| self.emoji.resolve(n)),
            None => Arc::default(),
        };
        let typing = self
            .typing
            .iter()
            .map(|t| TypingEntry {
                channel: t.channel.clone(),
                thread_ts: t.thread_ts.clone(),
                user: t.user.clone(),
                name: names.user(&t.user).unwrap_or_else(|| "Someone".into()),
            })
            .collect();
        let status_key = self.status_key(tz);
        let search = self.search.as_mut().map(|s| {
            s.view(&crate::search_state::Parts {
                hidden_files: &self.hidden_files,
                names: &names,
                convs: &self.convs,
                users: &self.users,
                presence: &self.presence,
                channels: &self.channels,
                channel_names: self.channel_names.1,
                // Both only grow, so the sum changes with either.
                emoji: self.emoji_gen + self.groups_gen,
                presence_gen: self.presence_gen,
                status: status_key,
                display_gen: self.display_gen,
                me: self.self_id.as_deref(),
                tz,
            })
        });
        let known = self.known_conversations();
        let me = self.self_id.as_deref();
        let joined = crate::channels::joined_names(&self.convs);
        let browser = self.channels.browser_view(&joined, self.channel_names.1);
        let person = |u: &UserRecord| {
            let presence = self.presence.get(&u.id).copied();
            crate::channels::person_row(u, presence, self.display.names, None)
        };
        let people = self.channels.people.iter().map(person).collect();
        let add_people = self
            .channels
            .add_people
            .iter()
            .map(|(u, already_member)| crate::channels::AddPersonRow {
                person: person(u),
                already_member: *already_member,
            })
            .collect();
        let (composer_placeholder, pane_label) = if channel_title.is_empty() {
            (String::new(), "Messages".to_string())
        } else {
            (format!("Message {channel_title}"), channel_title.clone())
        };
        let forward_targets = self.forward_query.as_deref().map_or_else(Vec::new, |q| {
            crate::sync::forward_targets(q, &sections, &self.recents)
        });
        let tone = self.tone();
        let frequent = self.frequent_emoji();
        let quick_reactions =
            crate::quick_reactions::shown(&self.choices.one_click, &frequent, &self.emoji, tone);
        let ephemerals = self
            .slash
            .rows
            .iter()
            .filter(|r| self.open.selected.as_ref() == Some(&r.rec.channel))
            .map(|r| r.row(&self.slash.bots, &names, tz))
            .collect();
        // Only the boxes on screen send: the open channel's and the open thread's.
        let audiences = [
            self.open.selected.as_deref(),
            thread.as_ref().map(|t| t.channel.as_str()),
        ]
        .into_iter()
        .flatten()
        .filter_map(|id| self.convs.iter().find(|c| c.id == id))
        .filter(|c| c.kind == ConversationKind::Channel)
        .map(|c| {
            let audience = crate::send_check::Audience {
                name: c.name.clone(),
                members: self.details.facts.get(&c.id).map_or(0, |f| f.count),
                roster: self.roster(&c.id),
                check_pending: self.check_pending(&c.id),
            };
            (c.id.clone(), audience)
        })
        .collect();
        let any_unread = self.to_mark_all().next().is_some();
        let self_name = me
            .and_then(|me| self.users.get(me))
            .map_or("", |u| self.display.names.of(u))
            .to_string();
        let dm_notice = self.dm_notice(&names, now, self_tz);
        ViewState {
            audiences,
            files_bar: self.files_bar(),
            absent_invite: self.details.invite.clone(),
            failed_load: self.failed_load.clone(),
            status: self.status.clone(),
            team_id: self.team_key(),
            workspace_name: self.workspace_name.clone(),
            workspace_url: crate::workspaces::url_host(&self.workspace_url),
            workspace_icon: self.workspace_icon.clone().map(MediaKey),
            sections,
            sections_editable: self.layout.sections.is_some(),
            sort: self.layout.sort,
            show: self.layout.show,
            hide_muted: self.layout.hide_muted,
            connecting_banner: self.connecting_banner,
            downloads: self.downloads.clone(),
            download_batches: self.download_batches.clone(),
            clip_load: self.clips.load.clone(),
            // Set when published (it depends on the media options, not the model).
            can_download: false,
            custom_emoji: self.emoji.clone(),
            drafts: self.drafts.clone(),
            pill_names: self.pill_names.1.clone(),
            recents: self.recents.clone(),
            searches: self.searches.clone(),
            self_presence: me.and_then(|me| self.presence.get(me)).copied(),
            self_away: self.own.away_by_hand() == Some(true),
            self_id: me.map(str::to_string),
            self_initial: crate::view::initial(&self_name),
            self_name,
            self_avatar: me
                .and_then(|me| self.users.get(me)?.avatar_url.clone())
                .map(MediaKey),
            typing,
            search,
            any_unread,
            saved_loaded: self.views.saved.tab(LaterTab::InProgress).loaded,
            saved_arrived: self.views.saved.tab(LaterTab::InProgress).arrived,
            toast: self.toast.current.clone(),
            can_back: self.history.can_step(false, |p| self.reaches(&known, p)),
            can_forward: self.history.can_step(true, |p| self.reaches(&known, p)),
            conversations: Arc::new(known.into_ids()),
            view,
            side,
            top_items,
            activity_unread: self.views.activity.unread(),
            later_due: self.views.saved.due_count(crate::saved::now_secs()),
            browser,
            create_channel: self.channels.create.clone(),
            people,
            people_for: self.channels.people_for.clone(),
            add_people,
            add_people_for: self.channels.add_people_for.clone(),
            pending_files: self.uploads.view(),
            snippets: self.snippets.view(),
            emoji_add: self.emoji_add.view.clone(),
            text_view: self.texts.view(),
            pdf_view: self.pdf.view(),
            deleted_files: self.hidden_files.deleted.clone(),
            // Set when published, as `can_download`.
            can_view_pdf: false,
            composer_restores: self.uploads.restores.list(),
            saved_drafts: self.saved_boxes(now, tz),
            draft_reverts: self.saved.reverts.list(),
            taken_back: self.take_back.count,
            // Set when published: the core keeps it outside the model.
            recordings_sent: Default::default(),
            new_message: self.uploads.outcome.clone(),
            new_message_kept: self.kept_new_message.clone(),
            kept_edits: self.kept_edits.clone(),
            failed_edits: self.failed_edits.list(),
            send_errors: Arc::new(
                (self.local.iter())
                    .filter(|l| l.failed)
                    .filter_map(|l| Some((l.id, self.send_errors.get(&l.id)?.clone())))
                    .collect(),
            ),
            refused_forms: self.refused_forms.list(),
            unconfirmed_edits: self.pending_edits.list(),
            self_status: me.and_then(|me| self.users.get(me)).and_then(|u| {
                crate::status::self_status(
                    u,
                    crate::saved::now_secs(),
                    self_tz,
                    self.display.clock,
                    |n| self.emoji.resolve(n),
                )
            }),
            status_dialog: self.status_dialog(tz),
            profile: self.profile_view(self_tz),
            full_profile: self.full_profile_view(self_tz),
            profile_saved: self.full_profile.saved.clone(),
            group: self.group_view(),
            bookmark_add: self.bookmark_add.clone(),
            switches: self.switches,
            forward_targets,
            quick_reactions,
            frequent_emoji: crate::emoji_use::refs(&frequent, &self.emoji),
            skin_tone: tone,
            open: ConvView {
                channel_tab: self.open.channel_files.tab,
                channel_files,
                selected: self.open.selected.clone(),
                channel_title,
                messages,
                has_older: self.has_older(),
                older: crate::PageState {
                    loading: self.open.older.loading,
                    failed: self.open.older.failed,
                    answered: self.open.older.answered,
                },
                last_own_ts,
                latest_known: self.open.window.latest_known,
                latest_ts: self
                    .open
                    .window
                    .latest_known
                    .then(|| newest_said(&self.open.messages))
                    .flatten(),
                composer_placeholder,
                pane_label,
                thread,
                selected_peer: self
                    .open
                    .selected
                    .as_deref()
                    .and_then(|id| peers.get(id))
                    .map(|p| p.to_string()),
                selected_presence: self
                    .open
                    .selected
                    .as_deref()
                    .and_then(|id| self.presence.get(*peers.get(id)?))
                    .copied(),
                has_newer: self.open.window.newer,
                newer: crate::PageState {
                    loading: self.open.window.newer && self.open.window.loading,
                    failed: self.open.window.newer_failed,
                    answered: self.open.window.newer_answered,
                },
                highlight: self.open.window.highlight.clone(),
                thread_highlight: self.open.window.thread_highlight.clone(),
                highlight_seq: self.jump_seq,
                day_scroll: self.open.window.scroll.clone(),
                unread_bar: self.unread_bar(),
                rows_asked: self.open.missed.as_ref().map(|m| m.ask),
                channel_created: self
                    .open
                    .selected
                    .as_deref()
                    .and_then(|c| self.details.facts.get(c))
                    .and_then(|f| f.created),
                composer_bar: self
                    .open
                    .selected
                    .as_deref()
                    .and_then(|c| self.composer_bar(c)),
                pins,
                bookmarks,
                autocomplete: self.ac_data(),
                scheduled_in_channel: self
                    .open
                    .selected
                    .as_deref()
                    .map_or(0, |c| self.scheduled_in(c)),
                ephemerals,
                channel_topic: self.channel_topic(),
                selected_kind: self.selected_kind(),
                header_people: self.header_people(),
                bell: self
                    .open
                    .selected
                    .as_deref()
                    .map(|c| self.bell(c, crate::saved::now_secs(), tz)),
                dm_notice,
            },
            autocomplete_search: self.ac_search.clone(),
            fold_all: self.slash.fold_all.clone(),
            gifs: self.gifs.clone(),
            gifs_allowed: self.gifs_allowed,
            gif_open: self.slash.gif_open.clone(),
            scheduled_count: self.scheduled.items.len(),
            composer_cleared: self.scheduled.cleared.clone(),
            control_menu,
            dialog,
            open_status_seq: self.slash.open_status_seq,
            slash_open: self.slash.opened.clone(),
            details: self.details_view(tz),
            notify_pane: self.notify_pane(),
            vip: self.vip_view(),
            dnd_menu: self.dnd.menu(now, self_tz, self.display.clock),
            dnd_badge,
        }
    }

    /// Slack's `is_general` flag, once a userBoot carried it, decides #general over the name.
    fn mark_general(&self, r: &mut ChannelRow) {
        if self.general.is_some() {
            r.general = crate::view::is_general(self.general.as_deref(), &r.id, &r.name);
        }
    }

    /// The open profile popover, built for the present time.
    fn profile_view(&self, tz: chrono_tz::Tz) -> Option<crate::profile::ProfileView> {
        let id = self.profile.as_deref()?;
        let mut p = crate::profile::build(
            id,
            self.users.get(id),
            crate::saved::now_secs(),
            tz,
            self.display.clock,
            |n| self.emoji.resolve(n),
        );
        p.presence = self.presence.get(id).copied();
        p.is_self = self.self_id.as_deref() == Some(id);
        (p.vip, p.vip_can_change) = self.vip_marks(id);
        p.dm_channel = self
            .convs
            .iter()
            .find(|c| c.kind == ConversationKind::Im && c.dm_peer.as_deref() == Some(id))
            .map(|c| c.id.clone());
        Some(p)
    }

    /// Bumps the channel names count when a conversation comes or goes, or its name, whether it
    /// is private, or whose it is changed.
    fn track_channel_names(&mut self) {
        let now = (self.convs.iter())
            .map(|c| (&c.id, &c.name, c.is_private, &c.dm_peer, &c.mpim_members));
        let known = (self.channel_names.0.iter()).map(|(i, n, p, d, m)| (i, n, *p, d, m));
        if !now.clone().eq(known) {
            self.channel_names.0 = now
                .map(|(i, n, p, d, m)| (i.clone(), n.clone(), p, d.clone(), m.clone()))
                .collect();
            self.channel_names.1 += 1;
        }
    }
}
