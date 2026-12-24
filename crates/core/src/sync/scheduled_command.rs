//! The commands of scheduled messages, [`crate::Command::Scheduled`].

use crate::richtext::Doc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScheduledCommand {
    /// Schedules `text` as typed for `post_at` (unix seconds; 5 minutes to 120 days ahead, D22)
    /// in `channel` or its thread. Nothing changes until Slack accepts it: then the composer's
    /// draft goes, [`ViewState::composer_cleared`] tells the app to clear it, and a toast says
    /// "Message scheduled for ..." with a "See all" action opening [`ViewKind::Scheduled`]. A
    /// refusal keeps the text and shows a toast with the reason.
    Schedule {
        channel: String,
        thread_ts: Option<String>,
        text: String,
        post_at: i64,
    },
    /// As [`ScheduledCommand::Schedule`] for a document: scheduled as `rich_text` blocks. The
    /// [`ViewState::composer_cleared`] signal carries the document.
    ScheduleDoc {
        conversation: String,
        thread: Option<String>,
        doc: Doc,
        post_at: i64,
    },
    /// Loads the scheduled messages (every page). Also sent by opening [`ViewKind::Scheduled`].
    LoadScheduled,
    /// Deletes scheduled message `id` of `channel`.
    DeleteScheduled { channel: String, id: String },
    /// Deletes scheduled message `id`, then posts its text now. A failed post puts the text
    /// into that conversation's composer ([`ViewState::composer_restores`]) with a toast.
    SendScheduledNow { channel: String, id: String },
    /// Moves scheduled message `id` to `post_at`: the new one is scheduled first, the old one
    /// deleted after, so a failure never loses the message.
    Reschedule {
        channel: String,
        id: String,
        post_at: i64,
    },
    /// Replaces scheduled message `id` with `doc` at the same time, in the same conversation
    /// and thread: the new one is scheduled first, the old one deleted after, so a failure never
    /// loses the message (a failed delete leaves both). An edit starts from
    /// [`crate::ScheduledRow::edit_doc`]. A blank `doc` does nothing.
    EditScheduled { id: String, doc: Doc },
}
