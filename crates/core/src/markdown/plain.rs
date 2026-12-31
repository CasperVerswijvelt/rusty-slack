//! A `markdown` block as mrkdwn, for what reads a message's text: notifications, previews,
//! search and copy. Names are not looked up here: mentions go back to their tokens.

use super::{Piece, parse};
use crate::mrkdwn::{NameLookup, Span, TextStyle};

pub(super) struct NoNames;

impl NameLookup for NoNames {
    fn user(&self, _: &str) -> Option<String> {
        None
    }
    fn channel(&self, _: &str) -> Option<String> {
        None
    }
}

/// A line per piece; a table's row is one line, its cells apart by bars. Rules say nothing.
pub(crate) fn mrkdwn(text: &str) -> String {
    let mut lines = Vec::new();
    for piece in parse(text, &NoNames) {
        match piece {
            Piece::Said(spans) | Piece::Header(spans) => lines.push(written(&spans)),
            Piece::Divider => {}
            Piece::Table { rows, .. } => lines.extend(rows.iter().map(|row| {
                let cells: Vec<_> = row.iter().map(|c| written(c)).collect();
                cells.join(" | ")
            })),
        }
    }
    lines.retain(|l| !l.trim().is_empty());
    lines.join("\n")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `text` between the marks of `style`, which go inside its outer white space.
fn marked(text: String, style: TextStyle) -> String {
    let core = text.trim();
    if core.is_empty() {
        return text;
    }
    let mut marks = String::new();
    for (on, mark) in [
        (style.bold, '*'),
        (style.italic, '_'),
        (style.strike, '~'),
        (style.code, '`'),
    ] {
        if on {
            marks.push(mark);
        }
    }
    let closing: String = marks.chars().rev().collect();
    let lead = &text[..text.len() - text.trim_start().len()];
    let tail = &text[text.trim_end().len()..];
    format!("{lead}{marks}{core}{closing}{tail}")
}

fn written(spans: &[Span]) -> String {
    let mut out = String::new();
    let mut quoted = false;
    for span in spans {
        let said = match span {
            Span::Text { text, style } => marked(escape(text), *style),
            Span::CodeBlock(code) => format!("```{}```", escape(code)),
            Span::QuoteStart => {
                if !out.is_empty() && !out.ends_with('\n') {
                    out.push('\n');
                }
                quoted = true;
                out.push_str("&gt; ");
                continue;
            }
            Span::QuoteEnd => {
                quoted = false;
                out.push('\n');
                continue;
            }
            Span::Link { url, text, style } => {
                let label = if text == url {
                    String::new()
                } else {
                    format!("|{}", escape(text))
                };
                marked(format!("<{}{label}>", escape(url)), *style)
            }
            Span::UserMention { id, style, .. } => marked(format!("<@{id}>"), *style),
            Span::ChannelMention { id, style, .. } => marked(format!("<#{id}>"), *style),
            Span::GroupMention { id, style, .. } => marked(format!("<!subteam^{id}>"), *style),
            Span::Broadcast { name, style } => marked(format!("<!{name}>"), *style),
            Span::Emoji(e) => format!(":{}:", e.name),
        };
        match quoted {
            true => out.push_str(&said.replace('\n', "\n&gt; ")),
            false => out.push_str(&said),
        }
    }
    out.trim_end_matches('\n').to_string()
}
