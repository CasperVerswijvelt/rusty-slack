//! Conversations in windows of their own: [`WindowCommand`], and which commands sent to such a
//! window ([`super::Core::send_in`]) act on its conversation.

use super::history::{refresh_channel, show_cached};
use super::serve::{Ctx, open_thread_pane};
use super::writes::mark;
use super::{
    ChannelAdminCommand, Command, FilesCommand, NoticeCommand, PdfCommand, ShareCommand,
    TextFilesCommand, closed_dms, link_open,
};
use crate::conversation_window::window_parts;
use crate::drafts::split_composer_key;
use crate::media::ClipKey;
use crate::on_view;
use crate::source::SlackSource;
use std::sync::Arc;

/// A window that shows a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Win {
    Main,
    /// The one [`WindowCommand::Open`] opened under this key: a channel, or a thread of one.
    Conv(String),
}

impl Win {
    /// Whether `cmd`, sent from this window, acts in it. Any other acts in the main one.
    pub fn takes(&self, cmd: &Command) -> bool {
        match self {
            Win::Main => true,
            Win::Conv(channel) => acts_in(cmd, channel),
        }
    }

    /// Whether `cmd`, sent from this window, puts something else on screen in the main one,
    /// which then has to be seen.
    pub fn shows_in_main(&self, cmd: &Command) -> bool {
        let Win::Conv(own) = self else { return false };
        match cmd {
            Command::Files(FilesCommand::Jump { channel, .. }) => {
                channel.as_deref() != Some(window_parts(own).0)
            }
            Command::OpenThread { .. } | Command::JumpToMessage { .. } => !acts_in(cmd, own),
            Command::OpenLinked { .. }
            | Command::OpenChannel(_)
            | Command::OpenDm { .. }
            | Command::OpenView(_) => true,
            _ => false,
        }
    }

    /// `cmd`, sent from this window, as the core gets it.
    pub fn address(&self, cmd: Command) -> Command {
        match self {
            Win::Conv(channel) if acts_in(&cmd, channel) => {
                Command::Window(WindowCommand::In(channel.clone(), Box::new(cmd)))
            }
            _ => cmd,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowCommand {
    /// Opens a channel, or one of its threads alone ([`crate::thread_window_key`]), beside the
    /// main window's conversation, into [`crate::ViewState::extra`]. One already there stays as
    /// it is. It leaves there by itself when you leave the channel or it is archived, deleted or
    /// closed.
    Open(String),
    Close(String),
    /// A command for the window of a channel: made by [`Win::address`].
    #[doc(hidden)]
    In(String, Box<Command>),
}

/// The context `cmd` runs in: its window's when it was sent to one. That of a closed window
/// changes nothing shown, but a message is still sent.
pub(super) fn target<S>(ctx: &Arc<Ctx<S>>, cmd: Command) -> (Arc<Ctx<S>>, Command) {
    match cmd {
        Command::Window(WindowCommand::In(channel, cmd)) => {
            let slot = ctx.model.lock().unwrap().slot_of(&channel);
            (ctx.at(Some(slot)), *cmd)
        }
        cmd => (ctx.clone(), cmd),
    }
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: WindowCommand) {
    match cmd {
        WindowCommand::Open(channel) => open(ctx, channel),
        WindowCommand::Close(channel) => {
            let mut m = ctx.model.lock().unwrap();
            if m.extra.contains_key(&channel) {
                m.closed_windows.push(&channel);
            }
            drop(m);
            close(ctx, &channel);
        }
        WindowCommand::In(..) => {}
    }
}

fn open<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, key: String) {
    let (channel, thread) = window_parts(&key);
    let channel = channel.to_string();
    let slot = {
        let mut m = ctx.model.lock().unwrap();
        if m.details_conv(&channel).is_none() {
            drop(m);
            return ctx.toast(link_open::CANNOT_OPEN, None);
        }
        m.open_extra(&key)
    };
    let Some(slot) = slot else { return };
    let ctx = ctx.at(Some(slot));
    closed_dms::opening(&ctx, &channel);
    if show_cached(&ctx, &channel) {
        if let Some(root) = thread {
            open_thread_pane(&ctx, channel.clone(), root.to_string());
        }
        ctx.spawn_pending(refresh_channel(ctx.clone(), channel));
    } else {
        // The cache could not be read, which it said: there is nothing to show.
        close(&ctx, &key);
    }
}

/// [`Command::WindowFocus`].
pub(super) fn focus<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, front: Option<Win>) {
    if ctx.model.lock().unwrap().front.0 != front {
        mark_read_here(ctx);
    }
    let (started, window) = {
        let mut m = ctx.model.lock().unwrap();
        let slot = match &front {
            Some(Win::Conv(channel)) => Some(m.slot_of(channel)),
            _ => None,
        };
        let Some(started) = m.set_front(front) else {
            return;
        };
        (started, ctx.at(slot))
    };
    if started {
        ctx.publish();
    }
    let timer = window.model.lock().unwrap().time_open_mark();
    on_view::start_timer(&window, timer);
}

/// The window in front is about to leave: what it already counted as read is marked at once.
pub(super) fn mark_read_here<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>) {
    let window = {
        let m = ctx.model.lock().unwrap();
        ctx.at(match &m.front.0 {
            Some(Win::Conv(channel)) => Some(m.slot_of(channel)),
            _ => None,
        })
    };
    let read = window.model.lock().unwrap().read_unmarked();
    if let Some((channel, ts)) = read {
        mark(&window, channel, ts);
    }
}

pub(super) fn close<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, channel: &str) {
    let front = ctx.model.lock().unwrap().front.0.clone();
    if front == Some(Win::Conv(channel.into())) {
        mark_read_here(ctx);
    }
    if ctx.model.lock().unwrap().drop_extra(channel) {
        ctx.publish();
    }
}

/// Whether `cmd` acts on the conversation in the window of `channel`. The others are the main
/// window's: what goes to another conversation, and what is not about one.
pub(super) fn acts_in(cmd: &Command, key: &str) -> bool {
    let (channel, only) = window_parts(key);
    // Another thread than the one a thread's window is for shows in the main one.
    if let Some(root) = only {
        match cmd {
            Command::OpenThread { ts, .. } if ts != root => return false,
            Command::JumpToMessage { thread_ts, .. } if thread_ts.as_deref() != Some(root) => {
                return false;
            }
            _ => {}
        }
    }
    let of = match cmd {
        Command::LoadOlder
        | Command::SetChannelTab(_)
        | Command::LoadMoreChannelFiles
        | Command::RetryChannelFiles
        | Command::CloseThread
        | Command::HighlightSeen { .. }
        | Command::RowsShown { .. }
        | Command::ConversationSeen(_)
        | Command::Notices(NoticeCommand::ThreadSeen { .. })
        | Command::RetrySend { .. }
        // From its "Files and links" tab: only its list may have the file.
        | Command::Files(
            FilesCommand::DownloadViewFile { .. }
            | FilesCommand::Delete { .. }
            | FilesCommand::Jump { .. },
        )
        | Command::Pdf(PdfCommand::Open { message: None, .. })
        | Command::TextFiles(TextFilesCommand::Open { message: None, .. }) => return true,
        Command::OpenThread { channel, .. }
        | Command::UnreadSeen { channel }
        | Command::JumpToUnread { channel }
        | Command::JumpToMessage { channel, .. }
        | Command::JumpToDate { channel, .. }
        | Command::LoadNewer { channel }
        | Command::JumpToLatest(crate::LatestJump { channel, .. })
        | Command::ViewedLatest { channel }
        | Command::ScrolledAway { channel }
        | Command::MarkRead { channel }
        | Command::MarkUnread { channel, .. }
        | Command::Send { channel, .. }
        | Command::SendDoc {
            conversation: channel,
            ..
        }
        // So its answer goes to the window it was sent from.
        | Command::RunSlash {
            conversation: channel,
            ..
        }
        | Command::Edit { channel, .. }
        | Command::EditDoc {
            conversation: channel,
            ..
        }
        | Command::Delete { channel, .. }
        | Command::HideUnfurl { channel, .. }
        | Command::ToggleReaction { channel, .. }
        | Command::AddReaction(channel, ..)
        | Command::NameReactors { channel, .. }
        | Command::InviteAbsent {
            conversation: channel,
            ..
        }
        | Command::TogglePin { channel, .. }
        | Command::ChangeTabs {
            conversation: channel,
            ..
        }
        | Command::ChannelAdmin(ChannelAdminCommand::Close { channel })
        | Command::LoadClip(ClipKey { channel, .. })
        | Command::Share(ShareCommand::Message { channel, .. })
        | Command::Pdf(PdfCommand::Open {
            message: Some((channel, _)),
            ..
        })
        | Command::TextFiles(
            TextFilesCommand::Expand { channel, .. }
            | TextFilesCommand::Open {
                message: Some((channel, _)),
                ..
            },
        )
        | Command::Files(
            FilesCommand::Download { channel, .. } | FilesCommand::DownloadAll { channel, .. },
        ) => channel.as_str(),
        Command::TakeBack(key) => split_composer_key(key).0,
        _ => return false,
    };
    of == channel
}
