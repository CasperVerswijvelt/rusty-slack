//! Decisions the composer's field leans on: what a link address is, whether a paste is a link,
//! and Cmd+Shift+F (the field's plain text read as markdown, marks and mentions kept).

use super::blocks::typed_links;
use super::{Doc, DocBlock, Inline, Style, normalize};
use std::ops::Range;

/// The schemes a control of an app message may open.
pub(crate) const CONTROL_SCHEMES: [&str; 3] = ["http", "https", "mailto"];

/// Whether `url` starts with a scheme a link may have (any case): those and `tel`. Others
/// (`javascript:`, `file:`, app schemes) are text.
pub(crate) fn link_scheme_allowed(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        CONTROL_SCHEMES
            .iter()
            .chain(&["tel"])
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
    })
}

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
    if let Some((_, rest)) = s.split_once("://") {
        return (link_scheme_allowed(s) && !rest.is_empty()).then(|| s.to_string());
    }
    let host = s.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let name = host.split(':').next().unwrap_or_default();
    let ok = name == "localhost"
        || (name.contains('.') && !name.starts_with('.') && !name.ends_with('.'));
    ok.then(|| format!("https://{s}"))
}

/// The link a paste over a selection makes: the whole clipboard text is one `http`, `https`,
/// `mailto` or `tel` address. `None` for anything else, which pastes as text.
pub fn pasted_url(text: &str) -> Option<String> {
    let s = text.trim();
    let lower = s.to_ascii_lowercase();
    let known = ["http://", "https://", "mailto:", "tel:"]
        .iter()
        .any(|p| lower.starts_with(p));
    (known && !s.chars().any(char::is_whitespace))
        .then(|| link_url(s))
        .flatten()
}

/// The characters no address runs over.
pub(crate) fn ends_address(c: char) -> bool {
    c.is_whitespace() || "<>\"|“”‘’„«»…、。，；：！？（）「」".contains(c)
}

/// The first `http`, `https` or `www.` address in `text` that starts a word; a `www.` one needs
/// a whole domain. Punctuation after it is the sentence's, as is a closing bracket it did not
/// open. A `,` ends it before `http(s)://`, and in its host before `www.`; a `www.` address
/// ends at any `,` in its host.
pub(crate) fn find_url(text: &str) -> Option<Range<usize>> {
    let lower = text.to_ascii_lowercase();
    lower.char_indices().find_map(|(start, _)| {
        let scheme = ["https://", "http://", "www."]
            .into_iter()
            .find(|p| lower[start..].starts_with(p))?;
        let bare = scheme == "www.";
        let body = start + scheme.len();
        let host = text[body..].chars().next()?;
        let in_word = text[..start]
            .ends_with(|c: char| c.is_ascii_alphanumeric() || (bare && "._-/@:".contains(c)));
        // Asked before the end is looked for: a refused address costs no more than its host.
        if in_word || !host.is_alphanumeric() || (bare && !is_domain(&text[start..])) {
            return None;
        }
        let rest = &text[start..];
        // Offsets agree: lowercasing ASCII keeps byte positions.
        let mut in_host = true;
        let end = lower[body..].char_indices().find(|&(i, c)| {
            in_host &= !"/?#".contains(c);
            let next = &lower[body + i + c.len_utf8()..];
            ends_address(c)
                || c == ','
                    && (next.starts_with("http://")
                        || next.starts_with("https://")
                        || in_host && (bare || next.starts_with("www.")))
        });
        let mut url = &rest[..end.map_or(rest.len(), |(i, _)| body + i - start)];
        // Per bracket kind: how many it opened and how many it closed, counted once.
        let mut open_close = ['(', '[', '{'].map(|o| {
            let c = match o {
                '(' => ')',
                '[' => ']',
                _ => '}',
            };
            (url.matches(o).count(), url.matches(c).count())
        });
        while let Some(last) = url.chars().next_back() {
            let drop = match last {
                ')' | ']' | '}' => {
                    let k = match last {
                        ')' => 0,
                        ']' => 1,
                        _ => 2,
                    };
                    let (open, close) = &mut open_close[k];
                    let unopened = *open < *close;
                    if unopened {
                        *close -= 1;
                    }
                    unopened
                }
                _ => ".,;:!?'*~`".contains(last),
            };
            if !drop {
                break;
            }
            url = &url[..url.len() - last.len_utf8()];
        }
        Some(start..start + url.len())
    })
}

/// Whether the `www.` address at the start of `rest` names a host: three or more labels, the
/// last of letters, and after it only what may follow one.
fn is_domain(rest: &str) -> bool {
    let end = rest.find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '.'));
    let (host, tail) = rest.split_at(end.unwrap_or(rest.len()));
    let after = tail.trim_start_matches(|c| ".;:!?'*~`)]}".contains(c));
    let mut labels = host.trim_end_matches('.').rsplit('.');
    let top = labels.next().unwrap_or_default();
    (tail.starts_with(['/', '?', '#', ':'])
        || after
            .chars()
            .next()
            .is_none_or(|c| c == ',' || ends_address(c)))
        && top.chars().count() >= 2
        && top.chars().all(char::is_alphabetic)
        && labels.clone().count() >= 2
        && labels.all(|l| !l.is_empty())
}

impl Doc {
    /// The document as an edit field starts with it: a bare address that sending links anyway is
    /// plain text, because typing in or after a link changes its label and not where it goes.
    pub fn for_editing(mut self) -> Doc {
        let open = |line: &mut Vec<Inline>| {
            let original = normalize(line.drain(..));
            // Sending must make the same of the converted line as of the original: next to other
            // text or in code, an address is no longer found whole, so the link stays.
            let convert = |www: bool| {
                let converted = normalize(original.iter().cloned().map(|i| match i {
                    Inline::Link {
                        url,
                        text: None,
                        style,
                    } if find_url(&url) == Some(0..url.len()) => Inline::Text { text: url, style },
                    // A typed `www.` address, as Slack links it.
                    Inline::Link {
                        url,
                        text: Some(t),
                        style,
                    } if www
                        && url.strip_prefix("http://") == Some(t.as_str())
                        && find_url(&t) == Some(0..t.len()) =>
                    {
                        Inline::Text { text: t, style }
                    }
                    i => i,
                }));
                (normalize(converted.iter().flat_map(typed_links))
                    == normalize(original.iter().flat_map(typed_links)))
                .then_some(converted)
            };
            // A `www.` link that would not be found again keeps no other address from opening.
            let read = convert(true).or_else(|| convert(false));
            *line = read.unwrap_or(original);
        };
        for b in &mut self.blocks {
            match b {
                DocBlock::Paragraph(line) | DocBlock::Quote(line) => open(line),
                DocBlock::List { items, .. } => items.iter_mut().for_each(open),
                DocBlock::Code { .. } | DocBlock::Other(_) => {}
            }
        }
        self
    }

    /// The edit field holds code blocks and lists without their attributes: each code block whose
    /// text is unchanged from `source` (in order) gets its quote border and language back, and
    /// the n-th list of one style and indent gets the border and numbering offset of the n-th
    /// such list of `source`, even when its items changed.
    pub fn with_code_attrs_of(mut self, source: &Doc) -> Doc {
        let mut lists: Vec<_> = source
            .blocks
            .iter()
            .filter_map(|b| match b {
                DocBlock::List {
                    ordered,
                    indent,
                    offset,
                    border,
                    ..
                } => Some((*ordered, *indent, *offset, *border)),
                _ => None,
            })
            .collect();
        for b in &mut self.blocks {
            if let DocBlock::List {
                ordered,
                indent,
                offset,
                border,
                ..
            } = b
                && let Some(i) = lists
                    .iter()
                    .position(|(o, n, ..)| (o, n) == (&*ordered, &*indent))
            {
                let (_, _, off, br) = lists.remove(i);
                (*offset, *border) = (off, br);
            }
        }
        let mut from = source.blocks.iter().filter_map(|b| match b {
            DocBlock::Code {
                text,
                border,
                language,
            } => Some((text, *border, language)),
            _ => None,
        });
        for b in &mut self.blocks {
            let DocBlock::Code {
                text,
                border,
                language,
            } = b
            else {
                continue;
            };
            let mut rest = from.clone();
            if let Some(i) = rest.position(|(t, ..)| t == text) {
                let (_, b0, l0) = from.nth(i).expect("position found it");
                (*border, *language) = (b0, l0.clone());
            }
        }
        self
    }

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
                out.extend(typed_mrkdwn(&plain.join("\n")).blocks);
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
                    match typed_mrkdwn(text).blocks.as_slice() {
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

/// Typed text read as mrkdwn: its `&` is no entity, so `&lt;` stays as typed.
fn typed_mrkdwn(text: &str) -> Doc {
    Doc::from_mrkdwn(&text.replace('&', "&amp;"))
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
