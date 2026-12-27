//! Underline. A message is drawn from its mrkdwn text, which has none; its `rich_text` blocks
//! say which words are underlined, and those are found in the parsed spans.

use crate::mrkdwn::{Span, TextStyle};
use serde_json::Value;
use std::ops::Range;

/// `spans` with what `rich_text` underlines marked. Without any underline they come back as
/// they are. Underlined text and links are marked; mentions and emoji are not.
pub(crate) fn apply(spans: Vec<Span>, rich_text: &[Value]) -> Vec<Span> {
    if !rich_text.iter().any(has_underline) {
        return spans;
    }
    let (mut said, mut ranges) = (String::new(), Vec::new());
    for block in rich_text {
        collect(block, &mut said, &mut ranges);
    }
    let found = find(&said, &ranges, &shown(&spans));
    mark(spans, &found)
}

fn underlined(v: &Value) -> bool {
    v["style"]["underline"].as_bool() == Some(true)
}

fn children(v: &Value) -> &[Value] {
    v["elements"].as_array().map_or(&[], Vec::as_slice)
}

fn has_underline(v: &Value) -> bool {
    underlined(v) || children(v).iter().any(has_underline)
}

/// The words of `v` into `said`, a line break after each element that holds others, and the
/// underlined ones into `ranges`.
fn collect(v: &Value, said: &mut String, ranges: &mut Vec<Range<usize>>) {
    let words = match v["type"].as_str() {
        Some("text") => v["text"].as_str(),
        Some("link") => v["text"].as_str().or_else(|| v["url"].as_str()),
        _ => None,
    };
    if let Some(words) = words {
        let start = said.len();
        said.push_str(words);
        if underlined(v) {
            ranges.push(start..said.len());
        }
    }
    for child in children(v) {
        collect(child, said, ranges);
    }
    if v.get("elements").is_some() {
        said.push('\n');
    }
}

/// The text of a span that can be underlined.
fn words(span: &Span) -> Option<&str> {
    match span {
        Span::Text { text, .. } | Span::Link { text, .. } | Span::CodeBlock(text) => Some(text),
        _ => None,
    }
}

fn shown(spans: &[Span]) -> String {
    let mut out = String::new();
    for span in spans {
        match span {
            Span::QuoteStart | Span::QuoteEnd => out.push('\n'),
            other => out.push_str(words(other).unwrap_or_default()),
        }
    }
    out
}

/// More underlined pieces than this are not marked: each is searched for in the whole text.
const MOST: usize = 500;

/// Where each line of the `ranges` of `said` is in `shown`: the same occurrence of the same
/// words, so that list markers and quote edges do not count.
fn find(said: &str, ranges: &[Range<usize>], shown: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    for range in ranges.iter().take(MOST) {
        let mut at = range.start;
        for line in said[range.clone()].split('\n') {
            if !line.trim().is_empty() {
                let before = said[..at].matches(line).count();
                if let Some((i, _)) = shown.match_indices(line).nth(before) {
                    out.push(i..i + line.len());
                }
            }
            at += line.len() + 1;
        }
    }
    out
}

/// Text spans are cut at the edges of `found` (byte ranges of [`shown`], in order); a link is
/// underlined whole.
fn mark(spans: Vec<Span>, found: &[Range<usize>]) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len());
    let mut start = 0;
    for span in spans {
        let quote_edge = matches!(span, Span::QuoteStart | Span::QuoteEnd);
        let end = start + words(&span).map_or(usize::from(quote_edge), str::len);
        let here = found.iter().filter(|r| r.start < end && r.end > start);
        match span {
            Span::Text { text, style } if here.clone().next().is_some() => {
                let under = TextStyle {
                    underline: true,
                    ..style
                };
                let mut done = 0;
                let mut piece = |to: usize, style: TextStyle| {
                    if to > done {
                        let text = text[done..to].to_string();
                        out.push(Span::Text { text, style });
                        done = to;
                    }
                };
                for r in here {
                    piece(r.start.saturating_sub(start), style);
                    piece((r.end - start).min(text.len()), under);
                }
                piece(text.len(), style);
            }
            Span::Link { url, text, style } => {
                let style = TextStyle {
                    underline: style.underline || here.clone().next().is_some(),
                    ..style
                };
                out.push(Span::Link { url, text, style });
            }
            other => out.push(other),
        }
        start = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mrkdwn::{NameLookup, parse_mrkdwn};
    use serde_json::json;

    struct Names;

    impl NameLookup for Names {
        fn user(&self, _: &str) -> Option<String> {
            Some("Ana".into())
        }
        fn channel(&self, _: &str) -> Option<String> {
            None
        }
    }

    fn rich(elements: Value) -> Vec<Value> {
        vec![json!({"type": "rich_text", "elements": elements})]
    }

    fn text(t: &str, underline: bool) -> Value {
        json!({"type": "text", "text": t, "style": {"underline": underline}})
    }

    /// The underlined texts.
    fn marked(spans: &[Span]) -> Vec<&str> {
        spans
            .iter()
            .filter_map(|s| match s {
                Span::Text { text, style } | Span::Link { text, style, .. } if style.underline => {
                    Some(text.as_str())
                }
                _ => None,
            })
            .collect()
    }

    /// `spans` without underline, neighbouring text of one style joined again.
    fn plain(spans: Vec<Span>) -> Vec<Span> {
        let mut out: Vec<Span> = Vec::new();
        for mut span in spans {
            if let Span::Text { style, .. } | Span::Link { style, .. } = &mut span {
                style.underline = false;
            }
            match (out.last_mut(), span) {
                (
                    Some(Span::Text { text, style }),
                    Span::Text {
                        text: next,
                        style: s,
                    },
                ) if *style == s => text.push_str(&next),
                (_, span) => out.push(span),
            }
        }
        out
    }

    #[test]
    fn only_the_underlined_words_differ_from_the_plain_message() {
        let raw = "<@U1> ship it, *ship* <https://e.com|the notes> :+1:\n• ship one\n• two\n\
                   &gt; ship &amp; go\n```ship```\nend";
        let item = |t: Value| json!({"type": "rich_text_section", "elements": [t]});
        let blocks = rich(json!([
            {"type": "rich_text_section", "elements": [
                {"type": "user", "user_id": "U1"},
                text(" ship it, ", false), text("ship", false), text(" ", false),
                {"type": "link", "url": "https://e.com", "text": "the notes",
                 "style": {"underline": true}},
            ]},
            {"type": "rich_text_list", "style": "bullet",
             "elements": [item(text("ship one", false)), item(text("two", true))]},
            {"type": "rich_text_quote",
             "elements": [text("ship", true), text(" & go", false)]},
            {"type": "rich_text_preformatted", "elements": [text("ship", false)]},
        ]));
        let before = parse_mrkdwn(raw, &Names);
        let after = apply(before.clone(), &blocks);
        assert_eq!(marked(&after), ["the notes", "two", "ship"]);
        // The fourth "ship" is the underlined one, inside the quote.
        let quote = after.iter().position(|s| *s == Span::QuoteStart).unwrap();
        assert!(matches!(
            &after[quote + 1],
            Span::Text { text, style } if text == "ship" && style.underline
        ));
        assert_eq!(plain(after), before);
    }

    #[test]
    fn nothing_changes_without_underline_or_when_the_words_are_not_there() {
        let before = parse_mrkdwn("some words", &Names);
        for block in [
            rich(json!([])),
            rich(json!([{"type": "rich_text_section", "elements": [text("some words", false)]}])),
            rich(json!([{"type": "rich_text_section", "elements": [text("other", true)]}])),
            vec![json!(null)],
        ] {
            assert_eq!(apply(before.clone(), &block), before, "{block:?}");
        }
    }

    #[test]
    fn an_underline_over_lines_marks_each() {
        let before = parse_mrkdwn("a one\ntwo b", &Names);
        let blocks = rich(json!([{"type": "rich_text_section",
            "elements": [text("a ", false), text("one\ntwo", true), text(" b", false)]}]));
        assert_eq!(marked(&apply(before, &blocks)), ["one", "two"]);
    }
}
