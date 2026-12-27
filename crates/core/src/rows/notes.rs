//! The plain lines a message shows for what is missing from it.

use crate::said::NOTHING;
use crate::view::{MessageRow, SendState};
use slack_store::{BlockRecord, FileRecord};

/// Why a file is not there to show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Gone {
    Deleted,
    Limit,
    NoAccess,
    Unreadable,
}

impl Gone {
    /// Of a file as Slack sent it; `None` when it can be shown.
    pub fn of(f: &FileRecord) -> Option<Self> {
        let limit = f.mode.as_deref() == Some("hidden_by_limit");
        match f.access.as_deref() {
            _ if limit => Some(Gone::Limit),
            None | Some("visible") => None,
            Some("file_not_found") => Some(Gone::Deleted),
            Some("access_denied") => Some(Gone::NoAccess),
            // Asked for by itself it may be there, but nothing of it is known here.
            Some(_) if f.url_private.is_none() && f.permalink.is_none() => Some(Gone::Unreadable),
            Some(_) => None,
        }
    }

    pub fn line(self, several: bool) -> &'static str {
        match (self, several) {
            (Gone::Deleted, false) => "This file was deleted.",
            (Gone::Deleted, true) => "Some files were deleted.",
            (Gone::Limit, false) => "This file is hidden by the workspace's storage limit.",
            (Gone::Limit, true) => "Some files are hidden by the workspace's storage limit.",
            (Gone::NoAccess, false) => "You don't have access to this file.",
            (Gone::NoAccess, true) => "You don't have access to some files.",
            (Gone::Unreadable, false) => "This file can't be shown here.",
            (Gone::Unreadable, true) => "Some files can't be shown here.",
        }
    }
}

/// One line per kind of `gone`.
pub(crate) fn file_notes(mut gone: Vec<Gone>) -> Vec<&'static str> {
    gone.sort();
    gone.chunk_by(|a, b| a == b)
        .map(|same| same[0].line(same.len() > 1))
        .collect()
}

/// Adds the line of a message that shows nothing at all. `blocks`: its own, as sent.
pub(crate) fn note_nothing(row: &mut MessageRow, blocks: &[BlockRecord]) {
    use crate::mrkdwn::Span;
    let blank = |s: &Span| match s {
        Span::Text { text, .. } | Span::CodeBlock(text) => text.trim().is_empty(),
        Span::QuoteStart | Span::QuoteEnd => true,
        _ => false,
    };
    let ruled = |b: &crate::BlockRow| matches!(b, crate::BlockRow::Divider);
    // A lone rule is what it was sent as.
    let only_rules = !blocks.is_empty() && blocks.iter().all(|b| *b == BlockRecord::Divider);
    if row.send_state == SendState::Sent
        && row.spans.iter().all(blank)
        && row.blocks.iter().all(ruled)
        && !only_rules
        && row.attachments.is_empty()
        && row.files.is_empty()
        && row.notes.is_empty()
        && row.membership.is_none()
    {
        row.notes.push(NOTHING);
    }
}
