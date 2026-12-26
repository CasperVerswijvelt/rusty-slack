//! The commands of the forward dialog, [`crate::Command::Share`].

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShareCommand {
    /// Forwards message `ts` of `channel` to conversation `to` with `note` (empty for none).
    /// A toast says how it went; its "View" action opens `to`. Where Slack has no forward the
    /// note and the message's link are posted instead (D16).
    Message {
        channel: String,
        ts: String,
        to: String,
        note: String,
    },
    /// Posts `url`, a file's page or a link, to conversation `to` under `note` (empty for none).
    /// A toast says how it went; its "View" action opens `to`.
    Link {
        to: String,
        url: String,
        note: String,
    },
    /// The forward modal's destinations for `text`, in [`ViewState::forward_targets`]: the
    /// switcher's matcher and order. An empty text lists the recents.
    Query { text: String },
    /// The forward modal opened: the query starts over, so the recents show, not the last
    /// query's matches.
    Open,
}
