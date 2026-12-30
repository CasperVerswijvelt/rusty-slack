//! Said of a message: its body when it has no text of its own, and the names of its controls.

use super::{Reading, picture_name, spoken_emoji};
use crate::mrkdwn::Span;
use crate::rows::content::{AttachmentRow, BlockRow, ContextItem};
use crate::view::{MessageRow, ReactionRow, SendState};

impl Reading {
    /// Starts another part, ending the one before with a full stop.
    fn next_part(&mut self) -> bool {
        let ended = self.text.is_empty() || self.text.ends_with(['.', '!', '?', ':', ',']);
        (ended || self.push(".")) && self.push(" ")
    }

    fn words(&mut self, text: &str) -> bool {
        text.is_empty() || (self.next_part() && self.push(text))
    }

    fn part(&mut self, spans: &[Span]) -> bool {
        spans.is_empty() || (self.next_part() && self.spans(spans))
    }

    /// False once the limit is reached, as all of these: nothing past it is looked at.
    fn blocks(&mut self, blocks: &[BlockRow]) -> bool {
        blocks.iter().all(|b| match b {
            BlockRow::Section { spans, fields, .. } => {
                self.part(spans) && fields.iter().all(|f| self.part(f))
            }
            BlockRow::Header(spans) => self.part(spans),
            BlockRow::Context(items) => items.iter().all(|i| match i {
                ContextItem::Text(spans) => self.part(spans),
                ContextItem::Image { alt, .. } => self.words(alt.as_deref().unwrap_or_default()),
            }),
            BlockRow::Table(t) => {
                self.words(&t.label) && t.rows.iter().skip(1).all(|r| self.words(&r.sentence))
            }
            BlockRow::Image { title, alt, .. } => match title {
                Some(title) => self.part(title),
                None => self.words(&picture_name(alt.as_deref(), None)),
            },
            BlockRow::Actions(list) => list.iter().all(|c| self.words(&c.control.label)),
            BlockRow::Divider => true,
        })
    }

    fn attachment(&mut self, a: &AttachmentRow) -> bool {
        if let Some(p) = &a.picture {
            return match &p.title {
                Some(title) => self.part(title),
                None => self.words(&picture_name(p.alt.as_deref(), None)),
            };
        }
        let head = [&a.service, &a.author];
        self.part(&a.pretext)
            && head.into_iter().flatten().all(|l| self.words(&l.name))
            && self.words(a.title.as_ref().map_or("", |t| &t.0))
            && self.part(&a.text)
            && (a.fields.iter()).all(|f| self.words(&f.title) && self.part(&f.spans))
            && self.blocks(&a.blocks)
            && self.words(a.footer.as_deref().unwrap_or_default())
    }
}

/// What `m` shows in place of a text, cut as a text is.
pub(super) fn read_body(m: &MessageRow) -> (String, bool) {
    let mut read = Reading::default();
    let _ = read.blocks(&m.blocks) && m.attachments.iter().all(|a| read.attachment(a));
    (read.text, read.cut)
}

/// The short word for what `m` shows after its text: a table, or a card.
pub(super) fn after_text(m: &MessageRow) -> Option<&'static str> {
    let table = |b: &[BlockRow]| b.iter().any(|b| matches!(b, BlockRow::Table(_)));
    if table(&m.blocks) || m.attachments.iter().any(|a| table(&a.blocks)) {
        Some("with a table")
    } else {
        (!m.attachments.is_empty()).then_some("with an attachment")
    }
}

impl ReactionRow {
    /// The pill's name, "sweat smile 2". Its pressed state says whether it is yours.
    pub fn a11y_label(&self) -> String {
        format!("{} {}", spoken_emoji(&self.emoji.name), self.count)
    }

    /// The pill's description: who reacted.
    pub fn who_said(&self) -> String {
        let name = spoken_emoji(&self.emoji.name);
        format!("{} reacted with {name}", self.who)
    }
}

/// A button on a file. Its name starts with the words it shows and ends with the file's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileButton<'a> {
    Download,
    Downloading,
    Retry,
    Open,
    /// With the words the system's file manager has for it.
    Reveal(&'a str),
}

/// "Download report.pdf".
pub fn file_button_label(button: FileButton, file: &str) -> String {
    match button {
        FileButton::Download => format!("Download {file}"),
        FileButton::Downloading => format!("Downloading {file}"),
        FileButton::Retry => format!("Retry download of {file}"),
        FileButton::Open => format!("Open downloaded {file}"),
        FileButton::Reveal(words) => format!("{words}, {file}"),
    }
}

/// Whether message `ts`, a sent row of `old`, was taken out of the list: `new` lacks it and
/// still has another row of `old`, or it was the only one and nothing is left. A list that shows
/// another part of the conversation has none of them.
pub fn message_removed<'a>(
    old: impl IntoIterator<Item = &'a MessageRow>,
    new: impl IntoIterator<Item = &'a MessageRow> + Clone,
    ts: &str,
) -> bool {
    let held = |ts: &str| new.clone().into_iter().any(|m| m.holds(ts));
    let old: Vec<&MessageRow> = old.into_iter().collect();
    let Some(at) = old.iter().position(|m| m.ts == ts) else {
        return false;
    };
    let kept = match old.len() {
        1 => new.clone().into_iter().next().is_none(),
        _ => old.iter().any(|m| m.ts != ts && held(&m.ts)),
    };
    old[at].send_state == SendState::Sent && !held(ts) && kept
}
