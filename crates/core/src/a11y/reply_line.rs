//! The closed reply line of a card of the Threads view.

use crate::views::ThreadItem;

/// What the line shows and what a screen reader calls it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyLine {
    /// The start of the draft, or the placeholder.
    pub text: String,
    pub draft: bool,
    /// Says which thread: the cards of one channel differ by who started them.
    pub label: String,
}

/// Characters of the draft the line keeps: more than any window shows.
const DRAFT_CHARS: usize = 120;

impl ThreadItem {
    /// `draft` is the box's text as it reads, pills by their names.
    pub fn reply_line(&self, draft: &str) -> ReplyLine {
        let start: String = (draft.lines().map(str::trim).find(|l| !l.is_empty()))
            .unwrap_or_default()
            .chars()
            .take(DRAFT_CHARS)
            .collect();
        let thread = match self.rows.first().map(|r| r.author.as_str()) {
            Some(author) if !author.is_empty() => {
                format!("Reply to {author}'s thread in {}", self.title)
            }
            _ => format!("Reply to thread in {}", self.title),
        };
        let draft = !start.is_empty();
        ReplyLine {
            label: match draft {
                true => format!("{thread}, draft: {start}"),
                false => thread,
            },
            text: if draft { start } else { "Reply...".into() },
            draft,
        }
    }
}
