//! What of an attachment has no place of its own in its row: a forwarded message's words and
//! pictures, and the names of its files.

use super::content::{
    BlockRow, block_rows, label, media_key, non_empty, plain_spans, rich_spans, said, text_spans,
};
use super::notes::Gone;
use crate::interact::uses::Controls;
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
            BlockRecord::Table(t) => lines.push(parse_mrkdwn(&t.words, names)),
            BlockRecord::Markdown(t) => {
                lines.push(parse_mrkdwn(&crate::markdown::mrkdwn(t), names));
            }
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

/// The blocks of a forwarded message that holds pictures or a table, drawn as a card's are, its
/// files' lines last. No controls: they are the source message's. Empty without either, where
/// [`forward_spans`] says it all.
pub(super) fn forward_blocks(
    a: &AttachmentRecord,
    names: &impl NameLookup,
    controls: &Controls,
) -> Vec<BlockRow> {
    if !a.message_blocks.iter().any(pictured) {
        return Vec::new();
    }
    let mut rows = block_rows(&a.message_blocks, names, controls, a.id);
    rows.retain_mut(|row| match row {
        BlockRow::Actions(_) => false,
        BlockRow::Section { accessory, .. } => {
            *accessory = None;
            true
        }
        _ => true,
    });
    let files = joined(file_lines(a).collect());
    if !files.is_empty() {
        rows.push(said(files));
    }
    rows
}

/// Whether words alone would lose something of `block`.
fn pictured(block: &BlockRecord) -> bool {
    let drawn = |url: &str| media_key(url).is_some();
    match block {
        BlockRecord::Table(_) => true,
        BlockRecord::Markdown(t) => crate::markdown::has_table(t),
        BlockRecord::Image { url, .. } => drawn(url),
        BlockRecord::Section {
            accessory_image, ..
        } => accessory_image.as_ref().is_some_and(|i| drawn(&i.url)),
        BlockRecord::Context { elements } => elements
            .iter()
            .any(|e| matches!(e, ContextElementRecord::Image { url, .. } if drawn(url))),
        _ => false,
    }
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
