//! Keywords: the comma list Slack keeps, and where they occur in text (whole words, any case).

use crate::mrkdwn::Span;
use std::ops::Range;

/// The keywords of a comma list, trimmed, blanks and repeats (any case) dropped, in order.
pub fn parse_keywords(csv: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for k in csv.split(',').map(str::trim).filter(|k| !k.is_empty()) {
        if !out.iter().any(|o| o.to_lowercase() == k.to_lowercase()) {
            out.push(k.to_string());
        }
    }
    out
}

fn word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The byte end in `text` of `keyword` starting at `at`, compared without case; `None` when it
/// is not there.
fn match_at(text: &str, at: usize, keyword: &str) -> Option<usize> {
    let mut rest = text[at..].char_indices();
    let mut end = at;
    for k in keyword.chars() {
        let (i, c) = rest.next()?;
        if !c.to_lowercase().eq(k.to_lowercase()) {
            return None;
        }
        end = at + i + c.len_utf8();
    }
    Some(end)
}

/// The byte ranges of `text` where a keyword occurs as a whole word, any case, sorted and
/// merged. A keyword edge that is a letter or digit needs a non-word neighbour (or the text's
/// edge) there: "release" matches "Release!" but not "releases" or "prerelease".
pub fn keyword_ranges(text: &str, keywords: &[String]) -> Vec<Range<usize>> {
    let mut found: Vec<Range<usize>> = Vec::new();
    for k in keywords.iter().map(|k| k.trim()).filter(|k| !k.is_empty()) {
        let first_word = k.chars().next().is_some_and(word_char);
        let last_word = k.chars().last().is_some_and(word_char);
        let mut prev: Option<char> = None;
        for (at, c) in text.char_indices() {
            let starts = !first_word || !prev.is_some_and(word_char);
            prev = Some(c);
            if !starts {
                continue;
            }
            let Some(end) = match_at(text, at, k) else {
                continue;
            };
            if last_word && text[end..].chars().next().is_some_and(word_char) {
                continue;
            }
            found.push(at..end);
        }
    }
    found.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<Range<usize>> = Vec::new();
    for r in found {
        match merged.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => merged.push(r),
        }
    }
    merged
}

/// The keyword matches of a row's spans: (index into `spans`, byte range of that text span).
/// Only plain text spans (not code) carry them.
pub(crate) fn span_hits(spans: &[Span], keywords: &[String]) -> Vec<(usize, Range<usize>)> {
    if keywords.is_empty() {
        return Vec::new();
    }
    spans
        .iter()
        .enumerate()
        .filter_map(|(i, s)| match s {
            Span::Text { text, style } if !style.code => Some((i, text)),
            _ => None,
        })
        .flat_map(|(i, text)| {
            keyword_ranges(text, keywords)
                .into_iter()
                .map(move |r| (i, r))
        })
        .collect()
}
