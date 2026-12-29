//! What you do in an item of the Threads view, and its thread's read mark.

use super::channel_admin::refusal;
use super::serve::Ctx;
use crate::source::SlackSource;
use std::sync::Arc;

/// The reply box of an item. One is open at a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadsCommand {
    /// The box of thread `thread_ts` opened, in place of the one before: its files go up and
    /// "Undo send" stays while it is on screen. Its text and files are those of
    /// [`crate::composer_key`], as in the thread pane.
    BoxOpened { channel: String, thread_ts: String },
    /// That box closed. Leaving the view closes it too.
    BoxClosed { channel: String, thread_ts: String },
}

pub(super) fn handle<S: SlackSource + 'static>(ctx: &Arc<Ctx<S>>, cmd: ThreadsCommand) {
    match cmd {
        ThreadsCommand::BoxOpened { channel, thread_ts } => {
            let card = Some((channel.clone(), thread_ts));
            ctx.model.lock().unwrap().views.set_card(card);
            // Its channel may never have been open: whether it takes a send is not known yet.
            super::details::on_open(ctx, &channel);
        }
        ThreadsCommand::BoxClosed { channel, thread_ts } => {
            let mut m = ctx.model.lock().unwrap();
            m.views.close_card(&channel, &thread_ts);
        }
    }
    ctx.publish();
}

/// Your reply `ts` is in thread `root`: a listed one is read up to it. Quiet when Slack refuses,
/// as you did not ask for it.
pub(super) fn reply_sent<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    root: Option<&str>,
    ts: &str,
) {
    if let Some(root) = root.filter(|r| *r != ts) {
        mark_read(ctx, channel, root, Some(ts), false);
    }
}

/// Marks a listed unread thread read, up to `upto` or to its end. A refusal puts it back, with a
/// toast when `say`.
pub(super) fn mark_read<S: SlackSource + 'static>(
    ctx: &Arc<Ctx<S>>,
    channel: &str,
    root: &str,
    upto: Option<&str>,
    say: bool,
) {
    let marked = {
        let mut m = ctx.model.lock().unwrap();
        let me = m.self_id.clone();
        m.views.read_thread(channel, root, upto, me.as_deref())
    };
    let Some((ts, before)) = marked else { return };
    ctx.publish();
    ctx.withdraw(|n| n.thread_read(channel, root, Some(&ts)));
    let (ctx, channel, root) = (ctx.clone(), channel.to_string(), root.to_string());
    tokio::spawn(async move {
        let r = ctx.source.thread_mark(&channel, &root, &ts, true).await;
        let Err(e) = r else { return };
        let mut m = ctx.model.lock().unwrap();
        m.views.thread_not_read(&channel, &root, before);
        drop(m);
        let other = "Couldn't mark the thread as read. Try again.";
        let text = say.then(|| refusal(&e, "mark this as read", other));
        ctx.write_failed(e, text.as_deref());
    });
}
