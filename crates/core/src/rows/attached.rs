//! The words of an attachment that have no place of their own in its row: a forwarded message's,
//! and the names of its files.

use super::content::{label, non_empty, plain_spans, rich_spans, text_spans};
use super::notes::Gone;
use crate::mrkdwn::{NameLookup, Span, parse_literal, parse_mrkdwn};
use crate::view::file_row;
use slack_store::{AttachmentRecord, BlockRecord, ContextElementRecord};

/// The text of a forwarded message: the words of its blocks when there are any, each read as
/// its own kind of text and on its own line, else the attachment's plain `text`, else its
/// `fallback`. Then its files.
pub(super) fn forward_spans(a: &AttachmentRecord, names: &impl NameLookup) -> Vec<Span> {
    let mut lines: Vec<Vec<Span>> = Vec::new();
    // The text beside only rich text says the same, and names its channels.
    let mut own = false;
    for b in &a.message_blocks {
        own |= !matches!(b, BlockRecord::RichText(_) | BlockRecord::Divider);
        match b {
            BlockRecord::Section { text, fields, .. } => {
                lines.extend(text.iter().chain(fields).map(|t| text_spans(t, names)));
            }
            BlockRecord::Header { text } => lines.push(bold(plain_spans(text, names))),
            BlockRecord::Context { elements } => {
                lines.extend(elements.iter().filter_map(|e| match e {
                    ContextElementRecord::Text(t) => Some(text_spans(t, names)),
                    ContextElementRecord::Image { .. } => None,
                }));
            }
            BlockRecord::Image {
                url, alt, title, ..
            } => {
                let title = title.as_ref().map(|t| label(t, names));
                let name = title.or_else(|| non_empty(alt).map(str::to_string));
                lines.push(vec![linked(
                    name.unwrap_or_else(|| "Image".into()),
                    Some(url),
                )]);
            }
            BlockRecord::RichText(v) => lines.push(rich_spans(v, names)),
            BlockRecord::Actions { .. } | BlockRecord::Divider | BlockRecord::Other => {}
        }
    }
    let text = non_empty(&a.text);
    if lines.is_empty() || (!own && text.is_some()) {
        let fallback = || non_empty(&a.fallback).filter(|_| a.files.is_empty());
        let text = text.or_else(fallback).map(|t| parse_mrkdwn(t, names));
        lines = text.into_iter().collect();
    }
    lines.extend(file_lines(a));
    joined(lines)
}

/// Each on a line of its own.
pub(super) fn joined(lines: Vec<Vec<Span>>) -> Vec<Span> {
    let mut out: Vec<Span> = Vec::new();
    for spans in lines.into_iter().filter(|l| !l.is_empty()) {
        if !out.is_empty() {
            out.extend(parse_literal("\n"));
        }
        out.extend(spans);
    }
    out
}

/// The files inside an attachment, which have no card there: a name that opens the file's page,
/// or why there is none.
pub(super) fn file_lines(a: &AttachmentRecord) -> impl Iterator<Item = Vec<Span>> {
    a.files.iter().map(|f| match Gone::of(f) {
        Some(gone) => parse_literal(gone.line(false)),
        None => vec![linked(file_row(f).name, f.permalink.as_deref())],
    })
}

/// `text`, a link when `url` is one of the web.
fn linked(text: String, url: Option<&str>) -> Span {
    let style = Default::default();
    match url.filter(|u| u.starts_with("https://") || u.starts_with("http://")) {
        Some(url) => Span::Link {
            url: url.into(),
            text,
            style,
        },
        None => Span::Text { text, style },
    }
}

fn bold(mut spans: Vec<Span>) -> Vec<Span> {
    for s in &mut spans {
        if let Span::Text { style, .. } = s {
            style.bold = true;
        }
    }
    spans
}
