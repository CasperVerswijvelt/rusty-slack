//! The composer's rich text document and its converters: Slack `rich_text` blocks
//! (`blocks.rs`), mrkdwn and drafts (`mrkdwn_out.rs`, `mrkdwn_in.rs`), and typed markdown
//! (`markdown_typing.rs`).
//!
//! Canonical form, which every converter gives and round-trips: one `Paragraph` or `Quote`
//! per line (no `\n` inside), one `List` per run of items of one style, indent and border,
//! one `Code` per code block (its lines inside), and inlines with no empty text and no two
//! neighbouring texts of the same style.

mod blocks;
mod editing;
pub(crate) use editing::{ends_address, find_url};
mod markdown_typing;
mod mrkdwn_in;
mod mrkdwn_out;
pub use mrkdwn_out::unknown_label;
mod pill_names;
mod plain;

pub(crate) use editing::{CONTROL_SCHEMES, link_scheme_allowed};
pub use editing::{link_url, pasted_url};
pub use markdown_typing::{
    MarkdownConversion, fence_trigger, list_trigger, markdown_trigger, quote_trigger,
};
pub use pill_names::PillNames;

use serde_json::Value;

/// A rich text document.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Doc {
    pub blocks: Vec<DocBlock>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocBlock {
    Paragraph(Vec<Inline>),
    /// `indent` 0 is the base level. `offset` is where ordered numbering starts (0 counts
    /// from 1); the converters work it out for a list that continues an earlier one. `border`
    /// is a list inside a quote. Each item is one line.
    List {
        ordered: bool,
        indent: u8,
        offset: u32,
        border: bool,
        items: Vec<Vec<Inline>>,
    },
    Quote(Vec<Inline>),
    /// A code block. `border`: inside a quote. `language`: the syntax name Slack sent.
    Code {
        text: String,
        border: bool,
        language: Option<String>,
    },
    /// A block element this client does not edit, kept as Slack sent it.
    Other(Value),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text {
        text: String,
        style: Style,
    },
    /// `text` is the label; `None` shows the URL.
    Link {
        url: String,
        text: Option<String>,
        style: Style,
    },
    /// Mentions and emoji take no `code`: it is never written.
    User(String, Style),
    Channel(String, Style),
    Group(String, Style),
    Broadcast(Broadcast, Style),
    /// `name` without colons or tone; `skin_tone` 2 to 6. Two people's tones stay in the
    /// name (`handshake::skin-tone-2::skin-tone-3`) and `skin_tone` is `None`.
    Emoji {
        name: String,
        skin_tone: Option<u8>,
        style: Style,
    },
    /// An inline element this client does not edit, kept as Slack sent it.
    Other(Value),
}

impl Inline {
    /// A mention without its style, for the plain text of command arguments.
    pub(crate) fn unstyled(mut self) -> Self {
        if let Self::User(_, s) | Self::Channel(_, s) | Self::Group(_, s) | Self::Broadcast(_, s) =
            &mut self
        {
            *s = Style::default();
        }
        self
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
}

/// Which text form a converter reads or writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Slack's mrkdwn: entities for `&`, `<`, `>`; markers only at word edges.
    Mrkdwn,
    /// A draft (D2): backslash escapes, every unescaped marker counts.
    Draft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Broadcast {
    Here,
    Channel,
    Everyone,
}

impl Broadcast {
    fn word(self) -> &'static str {
        match self {
            Self::Here => "here",
            Self::Channel => "channel",
            Self::Everyone => "everyone",
        }
    }

    fn from_word(w: &str) -> Option<Self> {
        Some(match w {
            "here" => Self::Here,
            "channel" => Self::Channel,
            "everyone" => Self::Everyone,
            _ => return None,
        })
    }
}

impl Doc {
    /// Whether the document holds nothing to send: no blocks, or only whitespace text.
    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(DocBlock::is_blank)
    }

    /// Leading and trailing blank paragraphs left out, for sending.
    fn trimmed(&self) -> &[DocBlock] {
        let blank = |b: &DocBlock| matches!(b, DocBlock::Paragraph(i) if inlines_blank(i));
        let start = self
            .blocks
            .iter()
            .position(|b| !blank(b))
            .unwrap_or(self.blocks.len());
        let end = self
            .blocks
            .iter()
            .rposition(|b| !blank(b))
            .map_or(start, |e| e + 1);
        &self.blocks[start..end]
    }
}

impl DocBlock {
    /// A plain code block.
    pub fn code(text: impl Into<String>) -> Self {
        Self::Code {
            text: text.into(),
            border: false,
            language: None,
        }
    }

    fn is_blank(&self) -> bool {
        match self {
            Self::Paragraph(i) | Self::Quote(i) => inlines_blank(i),
            Self::List { items, .. } => items.iter().all(|i| inlines_blank(i)),
            Self::Code { text, .. } => text.trim().is_empty(),
            Self::Other(_) => false,
        }
    }
}

fn inlines_blank(inlines: &[Inline]) -> bool {
    inlines
        .iter()
        .all(|i| matches!(i, Inline::Text { text, .. } if text.trim().is_empty()))
}

/// `inlines` with empty texts dropped and neighbouring texts of one style joined.
fn normalize(inlines: impl IntoIterator<Item = Inline>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    for inline in inlines {
        match inline {
            Inline::Text { text, .. } if text.is_empty() => {}
            Inline::Text { text, style } => match out.last_mut() {
                Some(Inline::Text {
                    text: prev,
                    style: s,
                }) if *s == style => prev.push_str(&text),
                _ => out.push(Inline::Text { text, style }),
            },
            Inline::Link { url, text, style } => {
                let text = text.filter(|t| !t.is_empty() && *t != url);
                out.push(Inline::Link { url, text, style });
            }
            other => out.push(other),
        }
    }
    out
}

/// `inlines` split at the line breaks inside their texts, each line normalized.
fn split_lines(inlines: impl IntoIterator<Item = Inline>) -> Vec<Vec<Inline>> {
    let mut lines = vec![Vec::new()];
    for inline in inlines {
        match inline {
            Inline::Text { text, style } if text.contains('\n') => {
                for (n, part) in text.split('\n').enumerate() {
                    if n > 0 {
                        lines.push(Vec::new());
                    }
                    let line = lines.last_mut().expect("never empty");
                    line.push(Inline::Text {
                        text: part.to_string(),
                        style,
                    });
                }
            }
            other => lines.last_mut().expect("never empty").push(other),
        }
    }
    lines.into_iter().map(normalize).collect()
}

/// A list as written: neighbouring `List` blocks of one style, indent and border joined.
struct ListRun<'a> {
    ordered: bool,
    indent: u8,
    border: bool,
    /// The numbering offset Slack expects (continued after a nested list).
    offset: u32,
    items: Vec<&'a [Inline]>,
}

/// A block as written: lists joined into runs with their numbering worked out.
enum Out<'a> {
    Block(&'a DocBlock),
    List(ListRun<'a>),
}

/// `blocks` with neighbouring lists of one key joined. An ordered list continues the count of
/// the last list at its indent since the run of lists began (deeper counts reset when a
/// shallower list comes); one that starts a count keeps its own offset.
fn group_lists(blocks: &[DocBlock]) -> Vec<Out<'_>> {
    let mut out: Vec<Out> = Vec::new();
    // Per indent: (ordered, border, next offset).
    let mut counts: Vec<Option<(bool, bool, u32)>> = Vec::new();
    for b in blocks {
        let DocBlock::List {
            ordered,
            indent,
            offset,
            border,
            items,
        } = b
        else {
            counts.clear();
            out.push(Out::Block(b));
            continue;
        };
        if let Some(Out::List(run)) = out.last_mut()
            && (run.ordered, run.indent, run.border) == (*ordered, *indent, *border)
        {
            run.items.extend(items.iter().map(Vec::as_slice));
            if let Some(Some(c)) = counts.get_mut(*indent as usize) {
                c.2 += items.len() as u32;
            }
            continue;
        }
        let level = *indent as usize;
        counts.truncate(level + 1);
        counts.resize(level + 1, None);
        let start = match counts[level] {
            Some((o, br, next)) if *ordered && o == *ordered && br == *border => next,
            _ => *offset,
        };
        counts[level] = Some((*ordered, *border, start + items.len() as u32));
        out.push(Out::List(ListRun {
            ordered: *ordered,
            indent: *indent,
            border: *border,
            offset: start,
            items: items.iter().map(Vec::as_slice).collect(),
        }));
    }
    out
}
