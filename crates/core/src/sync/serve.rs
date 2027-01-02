//! The sync thread: its context, and the command loop.

pub(super) use super::ctx::user_message;
pub(crate) use super::ctx::{Ctx, SyncError};
use super::full::sync;
use super::history::{load_older, open_channel, open_thread};
use super::quit;
use super::reactions::toggle_reaction;
use super::writes::{delete, edit, mark, mark_after_delay};
use super::{Command, FlushTicket, NoticeCommand, display};
use super::{
    absent, ac, activity, add_list, attach, availability, back, bookmarks, channel_admin,
    channel_files, channels, cleanup, closed_dms, details, dialogs, disk, dnd, emoji, files, gifs,
    groups, header_tabs, interact, kept_files, later, link_open, notify, options, outgoing, pdf,
    people, pins, profile, profile_full, read_marks, recording, reminders, scheduled,
    section_layout, section_writes, sections, sent, share, side_choices, sidebar_filter, slash,
    snippet, status, take_back, text_files, thread_cards, unfurl, views, vip, windows,
};
use crate::compose::Outgoing;
use crate::demo;
use crate::drafts;
use crate::idle::Inbox;
use crate::media;
use crate::nav::NavTarget;
use crate::on_view;
use crate::realtime;
use crate::realtime_messages::name_reactors;
use crate::search_state;
use crate::source::SlackSource;
use crate::user_lookup;
use crate::{typing, window};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use tokio::sync::mpsc::UnboundedReceiver;

pub(super) fn run<S: SlackSource + 'static>(ctx: Arc<Ctx<S>>, rx: UnboundedReceiver<Command>) {
    let mut rt = tokio::runtime::Builder::new_current_thread();
    rt.enable_all();
    #[cfg(feature = "test-support")]
    rt.on_thread_park(crate::idle::parked);
    let rt = rt.build().expect("tokio runtime");
    rt.block_on(serve(ctx, rx));
}

/// Syncs, then handles commands in order until the [`Core`] is dropped. Model changes a
/// command makes at once happen here; Slack calls run in their own tasks.
pub(super) async fn serve<S: SlackSource + 'static>(
    ctx: Arc<Ctx<S>>,
    rx: UnboundedReceiver<Command>,
) {
    let mut inbox = Inbox::new(rx);
    // The cache knows the team: connect now, so an offline start keeps retrying.
    start_realtime(&ctx);
    if ctx.source.demo_live() {
        tokio::spawn(demo::ticker(ctx.clone()));
    }
    tokio::spawn(user_lookup::run(ctx.clone()));
    tokio::spawn(later::minute_ticks(ctx.clone()));
    tokio::spawn(reminders::watch(ctx.clone()));
    tokio::spawn(media::retry_ticks(ctx.clone()));
    tokio::spawn(media::remove_old_parts(ctx.clone()));
    media::restore_downloads(&ctx);
    kept_files::bring_back(&ctx);
    tokio::spawn(status::watch_expiry(ctx.clone()));
    tokio::spawn(views::watch_sections(ctx.clone()));
    tokio::spawn(disk::watch(ctx.clone()));
    tokio::spawn(sync(ctx.clone(), false));
    while let Some(cmd) = inbox.next().await {
        #[cfg(feature = "test-support")]
        if let Some(on) = ctx.shared.refuse.lock().unwrap().take() {
            ctx.store.lock().unwrap().read_only(on);
        }
        let (ctx, cmd) = windows::target(&ctx, cmd);
        if link_open::navigates(&cmd) && !ctx.is_window() {
            let mut m = ctx.model.lock().unwrap();
            m.nav_seq += 1;
            // A dropped Back or Forward leaves history on what shows. A further step goes on.
            if !matches!(cmd, Command::Back | Command::Forward) {
                m.history.settle(false);
            }
        }
        take_back::before(&ctx, &cmd);
        match cmd {
            Command::OpenLinked {
                channel,
                ts,
                thread_ts,
            } => link_open::open(&ctx, channel, ts, thread_ts),
            // Demo only: a channel you are not in opens as from a link.
            Command::OpenChannel(id) if demo::unjoined(&id) && !ctx.has_conversation(&id) => {
                link_open::open(&ctx, id, None, None)
            }
            Command::OpenChannel(id) => {
                if !demo::open_dialog(&ctx, &id) {
                    open_recorded(&ctx, id);
                }
            }
            Command::LeaveNewMessage { to } => super::new_message::left(&ctx, &to),
            Command::KeepNewMessage { users, doc } => {
                crate::unsent::edited(&ctx, users.is_empty() && doc.is_empty())
            }
            Command::Back | Command::Forward => back::step(&ctx, cmd == Command::Forward),
            Command::OpenView(_)
            | Command::MarkGroupRead { .. }
            | Command::LoadMoreThreads
            | Command::OpenThreadFromView { .. } => views::handle(&ctx, cmd),
            Command::LoadMoreActivity
            | Command::ActivityMarkRead { .. }
            | Command::ActivityClear { .. }
            | Command::OpenActivityItem { .. } => activity::handle(&ctx, cmd),
            Command::SaveMessage { .. }
            | Command::UnsaveMessage { .. }
            | Command::SetDue { .. }
            | Command::CompleteSaved { .. }
            | Command::UncompleteSaved { .. }
            | Command::OpenSavedItem { .. } => later::handle(&ctx, cmd),
            Command::Availability(a) => availability::handle(&ctx, a),
            Command::RunSlash { .. }
            | Command::RunPaneSlash(..)
            | Command::SlashAnswer(..)
            | Command::DismissEphemeral(_)
            | Command::PressEphemeral { .. } => slash::handle(&ctx, cmd),
            Command::UseControl { id, stamp, choice } => {
                interact::use_control(&ctx, id, stamp, choice)
            }
            Command::SearchControlOptions { .. }
            | Command::ToggleControlOption { .. }
            | Command::CloseControlMenu { .. } => options::handle(&ctx, cmd),
            Command::SetDialogText { .. }
            | Command::EnterDialogText { .. }
            | Command::SubmitDialog { .. }
            | Command::CloseDialog { .. } => dialogs::handle(&ctx, cmd),
            Command::OpenProfile { .. } | Command::CloseProfile => profile::handle(&ctx, cmd),
            Command::OpenFullProfile { .. }
            | Command::CloseFullProfile
            | Command::SaveProfile(_) => profile_full::handle(&ctx, cmd),
            Command::TogglePin { .. } | Command::LoadPins { .. } => pins::handle(&ctx, cmd),
            Command::OpenGroup { .. } | Command::CloseGroup | Command::MoreGroupMembers => {
                groups::handle(&ctx, cmd)
            }
            Command::SetPeopleQuery { .. } | Command::SetPeopleTab(_) => people::handle(&ctx, cmd),
            Command::Window(cmd) => windows::handle(&ctx, cmd),
            Command::Bookmark(cmd) => bookmarks::handle(&ctx, cmd),
            Command::ChannelAdmin(cmd) => channel_admin::handle(&ctx, cmd),
            Command::OpenDetails { .. }
            | Command::CloseDetails
            | Command::SetDetailsTab(_)
            | Command::SetMemberQuery { .. }
            | Command::SetTopic { .. }
            | Command::SetPurpose { .. }
            | Command::Rename { .. }
            | Command::Invite { .. }
            | Command::Remove { .. }
            | Command::Archive { .. } => details::handle(&ctx, cmd),
            Command::CheckMembers { .. } | Command::InviteAbsent { .. } => {
                absent::handle(&ctx, cmd)
            }
            Command::SetChannelLevel { .. }
            | Command::SetMuted { .. }
            | Command::Unmute { .. }
            | Command::TempMute { .. }
            | Command::SetGlobalLevel(_)
            | Command::SetKeywords { .. }
            | Command::SetMuteSounds(_) => notify::handle(&ctx, cmd),
            Command::Snooze { .. } | Command::EndSnooze | Command::SetSchedule(_) => {
                dnd::handle(&ctx, cmd)
            }
            Command::Scheduled(cmd) => scheduled::handle(&ctx, cmd),
            Command::Drafts(cmd) => sent::handle(&ctx, cmd),
            Command::AutocompleteSearch { .. } => ac::handle(&ctx, cmd),
            Command::ShowToast { text } => ctx.toast(text, None),
            Command::ToastOver { seq, over } => ctx.hold_toast(|t| {
                if over {
                    t.over = Some(seq);
                } else if t.over == Some(seq) {
                    t.over = None;
                }
            }),
            Command::ReaderActive(on) => ctx.hold_toast(|t| t.reader = on),
            Command::ToastUsed { seq } => ctx.used_toast(seq),
            Command::ShowOpenToast { text, target } => {
                ctx.toast_action(text, "Open", Some(Command::OpenComposer(target)))
            }
            Command::OpenComposer(_) => {}
            Command::SetChannelTab(_)
            | Command::LoadMoreChannelFiles
            | Command::RetryChannelFiles => channel_files::handle(&ctx, cmd),
            Command::ChangeTabs {
                conversation,
                change,
            } => header_tabs::change(&ctx, conversation, change),
            Command::Share(cmd) => share::handle(&ctx, cmd),
            Command::Files(cmd) => files::handle(&ctx, cmd),
            Command::AttachFiles { .. }
            | Command::AttachBytes { .. }
            | Command::RemovePending { .. }
            | Command::DiscardPending { .. }
            | Command::RetryPending { .. } => attach::handle(&ctx, cmd),
            Command::SendRecording { .. } | Command::DiscardRecording { .. } => {
                recording::handle(&ctx, cmd)
            }
            Command::Snippet(cmd) => snippet::handle(&ctx, cmd),
            Command::EmojiAdd(_) => emoji::handle(&ctx, cmd),
            Command::Threads(cmd) => thread_cards::handle(&ctx, cmd),
            Command::TextFiles(cmd) => text_files::handle(&ctx, cmd),
            Command::Pdf(cmd) => pdf::handle(&ctx, cmd),
            Command::Gif(cmd) => gifs::handle(&ctx, cmd),
            Command::BrowseChannels { .. }
            | Command::BrowseSortBy(_)
            | Command::BrowseKindOf(_)
            | Command::BrowseHideMine(_)
            | Command::BrowseMore
            | Command::CloseBrowser
            | Command::Join { .. }
            | Command::JoinShown { .. }
            | Command::Leave { .. }
            | Command::CreateChannel { .. }
            | Command::CloseCreateChannel
            | Command::PeopleSearch { .. }
            | Command::AddPeopleSearch { .. }
            | Command::OpenDm { .. }
            | Command::OpenDmAndSend { .. }
            | Command::OpenDmAndSendDoc { .. } => channels::handle(&ctx, cmd),
            Command::CloseConversation { channel } => closed_dms::close(&ctx, channel),
            // A sync already running runs once more, refetching then (#25).
            Command::Refresh => {
                ctx.refetch_again.store(true, Ordering::SeqCst);
                ctx.sync_again.store(true, Ordering::SeqCst);
                tokio::spawn(sync(ctx.clone(), false));
            }
            Command::Cleanup(_) => cleanup::handle(&ctx, cmd),
            Command::MarkUnread { channel, ts } => read_marks::mark_unread(&ctx, channel, ts),
            Command::MarkAllRead => read_marks::mark_all_read(&ctx),
            Command::MarkShownRead(scope) => read_marks::mark_shown_read(&ctx, scope),
            Command::AddPeopleMany(ask) => add_list::handle(&ctx, ask),
            Command::ChooseUnreadSection(id) => side_choices::choose_section(&ctx, id),
            Command::UndoMarkAllRead => read_marks::undo_mark_all_read(&ctx),
            // Checked here, in order, so a burst of requests fetches one page.
            Command::LoadOlder => {
                if let Some((id, oldest, detached)) = ctx.begin_older() {
                    tokio::spawn(load_older(ctx.clone(), id, oldest, detached));
                }
            }
            // Not silent: the click says it could not open.
            Command::OpenThread { channel, .. } if !ctx.has_conversation(&channel) => ctx.toast(
                "Couldn't open the thread. Open the conversation first.",
                None,
            ),
            Command::OpenThread { channel, ts } => open_thread_pane(&ctx, channel, ts),
            Command::CloseThread => {
                let mut m = ctx.model.lock().unwrap();
                m.open.thread = None;
                m.open.window.thread_highlight = None;
                drop(m);
                ctx.publish();
            }
            Command::Send { .. }
            | Command::SendDoc { .. }
            | Command::RetrySend { .. }
            | Command::DiscardFailed { .. } => outgoing::handle(&ctx, cmd),
            Command::Edit { channel, ts, text } => edit(&ctx, channel, ts, Outgoing::Text(text)),
            Command::EditDoc {
                conversation,
                ts,
                doc,
            } => edit(&ctx, conversation, ts, Outgoing::Doc(doc)),
            Command::DropRefusedForm(key) => {
                ctx.model.lock().unwrap().refused_forms.drop_kept(&key);
                ctx.publish();
            }
            Command::DropFailedEdit { channel, ts } => {
                ctx.model
                    .lock()
                    .unwrap()
                    .failed_edits
                    .drop_kept(&channel, &ts);
                ctx.publish();
            }
            Command::Delete { channel, ts } => delete(&ctx, channel, ts),
            Command::TakeBack(key) => take_back::press(&ctx, &key),
            Command::HideUnfurl {
                channel,
                ts,
                attachment_id,
            } => unfurl::hide(&ctx, channel, ts, attachment_id),
            Command::ToggleReaction { channel, ts, name } => {
                toggle_reaction(&ctx, channel, ts, name, false)
            }
            Command::AddReaction(channel, ts, name) => {
                toggle_reaction(&ctx, channel, ts, name, true)
            }
            Command::NameReactors { channel, ts, name } => {
                name_reactors(&ctx, &channel, &ts, &name)
            }
            Command::JumpToUnread { channel } => crate::unread_bar::jump(&ctx, channel),
            Command::UnreadSeen { channel } => {
                if ctx.model.lock().unwrap().dismiss_bar(&channel) {
                    ctx.publish();
                }
            }
            Command::Notices(NoticeCommand::ThreadSeen { channel, root, ts }) => {
                let front = {
                    let m = ctx.model.lock().unwrap();
                    m.in_front(&m.open)
                };
                if front {
                    ctx.withdraw(|n| n.thread_read(&channel, &root, Some(&ts)));
                }
            }
            Command::RowsShown { ask, shown } => {
                if ctx.model.lock().unwrap().rows_shown(ask, &shown) {
                    ctx.publish();
                }
            }
            Command::MarkRead { channel } => {
                let ts = {
                    let mut m = ctx.model.lock().unwrap();
                    m.end_bars(|c| c == channel);
                    m.drop_mark(&channel);
                    // Esc ends a mark unread's hold.
                    m.reads.held.remove(&channel);
                    m.read_target(&channel, None)
                };
                match ts {
                    Some(ts) => mark(&ctx, channel, ts),
                    // Already read: only the bar leaves.
                    None => ctx.publish(),
                }
            }
            Command::LoadMedia(key) => media::request(&ctx, key),
            Command::LoadClip(key) => media::load_clip(&ctx, key),
            Command::CancelClip(key) => media::cancel_clip(&ctx, &key),
            Command::SaveDraft { key, text } => drafts::save(&ctx, key, text),
            // `Core::send` made it a `SaveDraft`.
            Command::KeepEdit { .. } => {}
            // The inbox kept it.
            #[cfg(feature = "test-support")]
            Command::Idle(_) => {}
            Command::FlushDrafts(FlushTicket { ticket, quit }) => {
                disk::flush(&ctx);
                let wait = super::FLUSH_WAIT / 2;
                let marks = async {
                    if quit {
                        quit::send_marks(&ctx, wait).await;
                    }
                };
                tokio::join!(attach::delete_orphans(&ctx, wait), marks);
                let left = quit::count(&ctx);
                ctx.shared.unwritten.store(left, Ordering::SeqCst);
                ctx.shared.flushed(ticket);
            }
            Command::Notices(NoticeCommand::Adopt(ids)) => {
                let team = ctx.model.lock().unwrap().team_key();
                ctx.shared.notices.lock().unwrap().adopt(&team, &ids);
                reminders::changed(&ctx);
                ctx.publish();
            }
            Command::WindowFocus(front) => windows::focus(&ctx, front),
            Command::Typing { channel, .. } if !ctx.has_conversation(&channel) => {}
            Command::Typing { channel, thread_ts } => typing::typing_out(&ctx, channel, thread_ts),
            Command::SignOut => {
                attach::delete_orphans(&ctx, super::FLUSH_WAIT / 2).await;
                recording::end_all(&ctx);
                snippet::end_all(&ctx);
                ctx.sign_out().await;
                return recording::refuse_queued(&mut inbox.rx, &ctx.shared);
            }
            Command::Search { query, tab, page } => search_state::search(&ctx, query, tab, page),
            Command::SearchTab { tab } => search_state::show_tab(&ctx, tab),
            Command::RefineSearch { query, sort } => search_state::refine(&ctx, query, sort),
            Command::SearchOnlyMine(on) => search_state::only_mine(&ctx, on),
            Command::SearchPeopleOptions { text } => search_state::people_options(&ctx, text),
            Command::CloseSearch => {
                let mut m = ctx.model.lock().unwrap();
                if m.search.is_some() {
                    // By hand: history stays at the place then shown.
                    let shown = m.shown_place();
                    m.history.close_search(Some(shown));
                }
                search_state::close(&mut m);
                drop(m);
                ctx.publish();
            }
            Command::JumpToMessage {
                channel,
                ts,
                thread_ts,
            } => views::jump_to(&ctx, channel, ts, thread_ts),
            Command::JumpToDate {
                channel,
                target,
                now,
                tz,
            } => window::jump_to_date(&ctx, channel, crate::jump_point(target, now, tz)),
            Command::LoadNewer { channel } => window::load_newer(&ctx, channel),
            Command::JumpToLatest(jump) => window::jump_to_latest(&ctx, jump),
            Command::CreateSection { .. }
            | Command::RenameSection { .. }
            | Command::DeleteSection { .. }
            | Command::MoveToSection { .. }
            | Command::MoveHome { .. }
            | Command::SetStarred { .. } => section_writes::handle(&ctx, cmd),
            Command::MoveSection { .. } | Command::SetSectionSort { .. } => {
                section_layout::handle(&ctx, cmd)
            }
            Command::SetCollapsed { section, collapsed } => {
                sections::set_collapsed(&ctx, section, collapsed)
            }
            Command::SetAllCollapsed(collapsed) => sections::set_all_collapsed(&ctx, collapsed),
            Command::SetSort(sort) => sections::set_sort(&ctx, sort),
            Command::SetDisplay(d) => display::set(&ctx, d),
            Command::SetChoices(c) => {
                let shows = ctx.model.lock().unwrap().set_choices(c);
                if shows {
                    ctx.publish();
                }
            }
            Command::LeftOut(c) => crate::search_state::left_out_command(&ctx, c),
            Command::ConversationSeen(channel) => {
                let timer = ctx.model.lock().unwrap().set_seen(channel);
                on_view::start_timer(&ctx, timer);
            }
            Command::SetSidebarShow { .. }
            | Command::SetSectionShow { .. }
            | Command::SetHideMuted { .. } => sidebar_filter::handle(&ctx, cmd),
            Command::SetSideChoice(choice) => side_choices::set(&ctx, choice),
            Command::Vip(_) => vip::handle(&ctx, cmd),
            Command::HighlightSeen { pane } => {
                if window::seen(&mut ctx.model.lock().unwrap(), pane) {
                    ctx.publish();
                }
            }
            #[cfg(feature = "test-support")]
            Command::DemoTick => {
                let open = ctx.model.lock().unwrap().open.selected.clone();
                ctx.source.demo_tick(open.as_deref());
            }
            #[cfg(feature = "test-support")]
            Command::DemoMiss(count) => {
                let open = ctx.model.lock().unwrap().open.selected.clone();
                ctx.source.demo_miss(open.as_deref(), count);
            }
            Command::ScrolledAway { channel } => {
                ctx.model.lock().unwrap().scrolled_away(&channel);
            }
            Command::ViewedLatest { channel } => {
                let ts = {
                    let mut m = ctx.model.lock().unwrap();
                    // Newer messages are not loaded: none of them is seen. Marked unread:
                    // read only once opened again (D12). Nor when viewing marks nothing.
                    // Another window in front, a view or the files tab hides it: not seen.
                    if !m.in_sight(&channel) || m.jumped(&channel) || !m.auto_mark_allowed(&channel)
                    {
                        continue;
                    }
                    let own = m.open.messages.last().map(|r| r.ts.clone());
                    let latest = own.or_else(|| m.latest(&channel));
                    m.open.viewed = latest.clone().map(|ts| (channel.clone(), ts));
                    let ts = latest.filter(|ts| m.needs_mark(&channel, ts));
                    if let Some(ts) = &ts {
                        m.owe_mark(&channel, ts);
                    }
                    let key = ts.map(|ts| (channel, ts));
                    // Once per new latest: a mark already waiting for it is not restarted.
                    if key.is_none() || m.open.pending_mark == key {
                        continue;
                    }
                    m.open.pending_mark = key.clone();
                    key.map(|k| (k, m.choices_gen))
                };
                if let Some(((channel, ts), choice)) = ts {
                    // Counted: the sidebar is not final until it lands, and a snap
                    // taken just before it showed the row still unread.
                    ctx.spawn_pending(mark_after_delay(ctx.clone(), channel, ts, choice));
                }
            }
        }
    }
}

/// [`Command::OpenChannel`]: records and opens `id`; false when this sidebar lacks it.
pub(super) fn open_recorded<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) -> bool {
    if !record_open(ctx, &id) {
        return false;
    }
    open(ctx, id);
    true
}

/// [`open_recorded`] with `id` selected in the next view published, not in one a task makes
/// later. For the end of a New message page: the app closes the page on the view that says
/// so, and drops one opened before the selection follows.
pub(super) fn open_recorded_now<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) -> bool {
    if !record_open(ctx, &id) {
        return false;
    }
    ctx.model.lock().unwrap().show_messages();
    back::open(ctx, id);
    true
}

fn record_open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) -> bool {
    // Only a row of this sidebar: a click on another team's preview never lands here.
    let known = ctx.has_conversation(id);
    if known {
        let to = NavTarget::Conversation(id.to_owned());
        ctx.model.lock().unwrap().record(to);
    }
    known
}

/// [`Command::OpenThread`] of a conversation this sidebar has.
pub(super) fn open_thread_pane<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: String,
    ts: String,
) {
    // Another thread than the open one has no reply to flash.
    let seq = {
        let mut m = ctx.model.lock().unwrap();
        if !m.open.thread.as_ref().is_some_and(|t| t.is(&channel, &ts)) {
            m.open.window.thread_highlight = None;
        }
        m.open.thread_seq = m.seqs.next();
        m.open.thread_seq
    };
    tokio::spawn(open_thread(ctx.clone(), channel, ts, seq));
}

/// Opens conversation `id`, leaving the search results and any pane view. A side list stays.
fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: String) {
    ctx.model.lock().unwrap().show_messages();
    uncover(ctx, &id);
    ctx.spawn_pending(open_channel(ctx.clone(), id));
}

/// Closes what covers conversation `id` as it opens: a pane view and the search.
pub(super) fn uncover<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) {
    if uncover_unpublished(ctx, id) {
        ctx.publish();
    }
}

/// [`uncover`] without the publish; true when a search closed.
pub(super) fn uncover_unpublished<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, id: &str) -> bool {
    let search = {
        let mut m = ctx.model.lock().unwrap();
        views::close(&mut m);
        m.search.is_some()
    };
    if search {
        search_state::close(&mut ctx.model.lock().unwrap());
    }
    drafts::opened(ctx, id);
    closed_dms::opening(ctx, id);
    search
}

/// Asks the source for live events once the team is known, unless signed out.
pub(super) fn start_realtime<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let Some(team) = ctx.model.lock().unwrap().team_id.clone() else {
        return;
    };
    if *ctx.stop.borrow() || ctx.realtime_started.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(rt) = ctx.source.realtime(&team) {
        tokio::spawn(realtime::run(ctx.clone(), rt));
    }
}
