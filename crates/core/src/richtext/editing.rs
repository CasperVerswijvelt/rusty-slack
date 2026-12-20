//! Decisions the composer's field leans on: what a link address is, whether a paste is a link,
//! and Cmd+Shift+F (the field's plain text read as markdown, marks and mentions kept).

use super::{Doc, DocBlock, Inline, Style, normalize};

/// The address a link dialog saves for what was typed in its Link field: trimmed, a scheme
/// added when there is none. `None` for blank text, text with whitespace and a host that is
/// no name (no dot and not `localhost`).
pub fn link_url(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() || s.chars().any(char::is_whitespace) {
        return None;
    }
    if let Some(rest) = s.strip_prefix("mailto:").or_else(|| s.strip_prefix("tel:")) {
        return (!rest.is_empty()).then(|| s.to_string());
    }
    if let Some((scheme, rest)) = s.split_once("://") {
        let scheme_ok = !scheme.is_empty()
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
        return (scheme_ok && !rest.is_empty()).then(|| s.to_string());
    }
    let host = s.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let name = host.split(':').next().unwrap_or_default();
    let ok = name == "localhost"
        || (name.contains('.') && !name.starts_with('.') && !name.ends_with('.'));
    ok.then(|| format!("https://{s}"))
}

/// The link a paste over a selection makes: the whole clipboard text is one `http`, `https` or
/// `mailto` address. `None` for anything else, which pastes as text.
pub fn pasted_url(text: &str) -> Option<String> {
    let s = text.trim();
    let lower = s.to_ascii_lowercase();
    let known = ["http://", "https://", "mailto:"]
        .iter()
        .any(|p| lower.starts_with(p));
    (known && !s.chars().any(char::is_whitespace))
        .then(|| link_url(s))
        .flatten()
}

impl Doc {
    /// Cmd+Shift+F on the field's document: plain text is read as mrkdwn, everything the
    /// writer already formatted stays. Neighbouring paragraphs of plain text are read as one
    /// text (lists, quotes and code fences span lines); a paragraph that also holds a mark,
    /// a link or a mention converts its plain runs one by one, so a marker pair split by a
    /// mention stays as typed.
    pub fn apply_markdown(&self) -> Doc {
        let mut out = Vec::new();
        let mut plain: Vec<String> = Vec::new();
        let flush = |plain: &mut Vec<String>, out: &mut Vec<DocBlock>| {
            if !plain.is_empty() {
                out.extend(Doc::from_mrkdwn(&plain.join("\n")).blocks);
                plain.clear();
            }
        };
        for block in &self.blocks {
            let DocBlock::Paragraph(inlines) = block else {
                flush(&mut plain, &mut out);
                out.push(block.clone());
                continue;
            };
            if let Some(line) = plain_line(inlines) {
                plain.push(line);
                continue;
            }
            flush(&mut plain, &mut out);
            let converted = inlines.iter().flat_map(|i| match i {
                Inline::Text { text, style } if *style == Style::default() => {
                    match Doc::from_mrkdwn(text).blocks.as_slice() {
                        [DocBlock::Paragraph(p)] => p.clone(),
                        _ => vec![i.clone()],
                    }
                }
                other => vec![other.clone()],
            });
            out.push(DocBlock::Paragraph(normalize(converted)));
        }
        flush(&mut plain, &mut out);
        Doc { blocks: out }
    }
}

/// The text of a paragraph of unstyled text only.
fn plain_line(inlines: &[Inline]) -> Option<String> {
    let mut line = String::new();
    for i in inlines {
        match i {
            Inline::Text { text, style } if *style == Style::default() => line.push_str(text),
            _ => return None,
        }
    }
    Some(line)
}
