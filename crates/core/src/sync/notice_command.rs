//! The commands about posted notifications, [`crate::Command::Notices`].

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NoticeCommand {
    /// Ids an earlier run left delivered: this workspace's are taken back once read.
    Adopt(Vec<String>),
    /// The window in front shows the open thread's replies up to `ts`: their notifications are
    /// taken back. Nothing is marked read at Slack.
    ThreadSeen {
        channel: String,
        root: String,
        ts: String,
    },
}
