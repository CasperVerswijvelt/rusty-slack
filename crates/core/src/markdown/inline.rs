//! A paragraph's own markup: emphasis, code, links, images, escapes, and Slack's `<...>` tokens
//! and `:emoji:`. Delimiters pair off on a stack each, so the time is linear.

use crate::mrkdwn::{NameLookup, Span, TextStyle, emoji, parse_mrkdwn};
use crate::richtext::link_scheme_allowed;
use std::collections::HashMap;

const NONE: usize = usize::MAX;
const BOLD: usize = 0;
const ITALIC: usize = 1;
const STRIKE: usize = 2;
/// The longest link target, in characters. Past it the link stays text: brackets that nest
/// would else read the rest of the line once each.
const MAX_TARGET: usize = 4096;

/// Which links and images are read.
#[derive(Clone, Copy, PartialEq)]
enum Links {
    All,
    /// Inside a link's label: an image shows its alt text.
    Alt,
    /// Inside that alt text.
    None,
}

pub(super) fn parse(text: &str, names: &impl NameLookup) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let index = Index::new(&chars);
    spans(&chars, 0, chars.len(), &index, names, Links::All)
}

/// What is looked up ahead, built once per paragraph so that no unmatched marker costs a scan.
struct Index {
    /// Where the runs of backticks of each length start, in order.
    ticks: HashMap<usize, Vec<usize>>,
    /// The `]` or `)` that closes the bracket at each place.
    pairs: Vec<usize>,
    /// The first `>` and `<` at or after each place.
    gt: Vec<usize>,
    lt: Vec<usize>,
}

fn run(chars: &[char], at: usize) -> usize {
    chars[at..].iter().take_while(|c| **c == chars[at]).count()
}

impl Index {
    fn new(chars: &[char]) -> Self {
        let mut ticks: HashMap<usize, Vec<usize>> = HashMap::new();
        let mut i = 0;
        while i < chars.len() {
            let n = run(chars, i);
            if chars[i] == '`' {
                ticks.entry(n).or_default().push(i);
            }
            i += n;
        }
        let next = |of: char| {
            let mut out = vec![NONE; chars.len() + 1];
            for j in (0..chars.len()).rev() {
                out[j] = if chars[j] == of { j } else { out[j + 1] };
            }
            out
        };
        let mut index = Self {
            ticks,
            pairs: vec![NONE; chars.len()],
            gt: next('>'),
            lt: next('<'),
        };
        let (mut square, mut round) = (Vec::new(), Vec::new());
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '\\' => i += 1,
                '`' => {
                    let n = run(chars, i);
                    i = index.code_end(i, n).map_or(i + n, |end| end + n);
                    continue;
                }
                '[' => square.push(i),
                '(' => round.push(i),
                ']' => {
                    if let Some(open) = square.pop() {
                        index.pairs[open] = i;
                    }
                }
                ')' => {
                    if let Some(open) = round.pop() {
                        index.pairs[open] = i;
                    }
                }
                _ => {}
            }
            i += 1;
        }
        index
    }

    /// Where the run of `n` backticks that closes the one at `at` starts.
    fn code_end(&self, at: usize, n: usize) -> Option<usize> {
        let runs = self.ticks.get(&n)?;
        runs.get(runs.partition_point(|r| *r < at + n)).copied()
    }
}

enum Node {
    Text(String),
    Span(Span),
    Delim {
        mark: char,
        left: usize,
        /// The styles that end before this and start after it.
        ends: Vec<usize>,
        starts: Vec<usize>,
    },
}

fn punct(c: char) -> bool {
    !c.is_alphanumeric() && !c.is_whitespace()
}

/// Whether a run of `mark` between `before` and `after` can open and close emphasis.
fn flanks(mark: char, before: char, after: char) -> (bool, bool) {
    let left = !after.is_whitespace() && (!punct(after) || before.is_whitespace() || punct(before));
    let right =
        !before.is_whitespace() && (!punct(before) || after.is_whitespace() || punct(after));
    // An underscore inside a word is part of it.
    match mark {
        '_' => (
            left && (!right || punct(before)),
            right && (!left || punct(after)),
        ),
        _ => (left, right),
    }
}

/// The spans of `chars[from..to]`.
fn spans(
    chars: &[char],
    from: usize,
    to: usize,
    index: &Index,
    names: &impl NameLookup,
    links: Links,
) -> Vec<Span> {
    let mut nodes: Vec<Node> = Vec::new();
    // The open delimiters of each mark, as places in `nodes`.
    let mut open: [Vec<usize>; 3] = Default::default();
    let text = |nodes: &mut Vec<Node>, s: &str| match nodes.last_mut() {
        Some(Node::Text(t)) => t.push_str(s),
        _ => nodes.push(Node::Text(s.into())),
    };
    let mut i = from;
    while i < to {
        let c = chars[i];
        match c {
            '\\' if i + 1 < to && chars[i + 1].is_ascii_punctuation() => {
                text(&mut nodes, chars[i + 1].encode_utf8(&mut [0; 4]));
                i += 2;
                continue;
            }
            '&' => {
                let rest: String = chars[i..to.min(i + 5)].iter().collect();
                let entity = [("&lt;", "<"), ("&gt;", ">"), ("&amp;", "&")];
                if let Some((code, shown)) = entity.iter().find(|e| rest.starts_with(e.0)) {
                    text(&mut nodes, shown);
                    i += code.len();
                    continue;
                }
            }
            '`' => {
                let n = run(&chars[..to], i);
                let blank = |end: &usize| chars[i + n..*end].iter().all(|c| c.is_whitespace());
                let end = index.code_end(i, n).filter(|end| end + n <= to);
                match end.filter(|end| !blank(end)) {
                    Some(end) => {
                        let body: String = chars[i + n..end].iter().collect();
                        let body = body.replace('\n', " ");
                        let spaced = (body.strip_prefix(' ')).and_then(|b| b.strip_suffix(' '));
                        let body = spaced.unwrap_or(&body);
                        nodes.push(Node::Span(Span::Text {
                            text: body.into(),
                            style: TextStyle {
                                code: true,
                                ..Default::default()
                            },
                        }));
                        i = end + n;
                    }
                    None => {
                        text(&mut nodes, &"`".repeat(n));
                        i += n;
                    }
                }
                continue;
            }
            '!' | '[' if links == Links::All => {
                let at = i + usize::from(c == '!');
                if at < to
                    && chars[at] == '['
                    && let Some((found, end)) = link(chars, at, to, index, names, c == '!')
                {
                    nodes.extend(found.into_iter().map(Node::Span));
                    i = end;
                    continue;
                }
            }
            '!' if links == Links::Alt && i + 1 < to && chars[i + 1] == '[' => {
                if let Some(found) = destination(chars, i + 1, to, index) {
                    let alt = spans(chars, i + 2, found.close, index, names, Links::None);
                    nodes.extend(alt.into_iter().map(Node::Span));
                    i = found.end;
                    continue;
                }
            }
            '<' => {
                let end = index.gt[i + 1];
                if end < to
                    && index.lt[i + 1] > end
                    && let Some(span) = token(&chars[i + 1..end], names)
                {
                    nodes.push(Node::Span(span));
                    i = end + 1;
                    continue;
                }
            }
            ':' => {
                if let Some((span, len)) = emoji(&chars[i..to], names) {
                    nodes.push(Node::Span(span));
                    i += len;
                    continue;
                }
            }
            '*' | '_' | '~' => {
                let n = run(&chars[..to], i);
                let before = if i > from { chars[i - 1] } else { ' ' };
                let after = if i + n < to { chars[i + n] } else { ' ' };
                let (opens, closes) = flanks(c, before, after);
                // One tilde is just a tilde.
                if (c == '~' && n < 2) || !(opens || closes) {
                    text(&mut nodes, &c.to_string().repeat(n));
                } else {
                    delimit(&mut nodes, &mut open, c, n, opens, closes);
                }
                i += n;
                continue;
            }
            _ => {}
        }
        text(&mut nodes, c.encode_utf8(&mut [0; 4]));
        i += 1;
    }
    render(nodes)
}

fn slot(mark: char) -> usize {
    match mark {
        '*' => 0,
        '_' => 1,
        _ => 2,
    }
}

/// Adds a run of `n` marks, pairing it with the open ones it closes.
fn delimit(
    nodes: &mut Vec<Node>,
    open: &mut [Vec<usize>; 3],
    mark: char,
    n: usize,
    opens: bool,
    closes: bool,
) {
    let k = slot(mark);
    let (mut left, mut ends) = (n, Vec::new());
    while closes && left > 0 {
        let Some(&at) = open[k].last() else { break };
        let Node::Delim {
            left: theirs,
            starts,
            ..
        } = &mut nodes[at]
        else {
            break;
        };
        let used = match mark {
            '~' if left < 2 || *theirs < 2 => break,
            '~' => 2,
            _ if left >= 2 && *theirs >= 2 => 2,
            _ => 1,
        };
        let style = match (mark, used) {
            ('~', _) => STRIKE,
            (_, 2) => BOLD,
            _ => ITALIC,
        };
        starts.push(style);
        ends.push(style);
        *theirs -= used;
        left -= used;
        if *theirs == 0 {
            open[k].pop();
        }
        // What opened inside the pair cannot close outside it.
        for other in open.iter_mut() {
            while other.last().is_some_and(|o| *o > at) {
                other.pop();
            }
        }
    }
    if opens && left > 0 {
        open[k].push(nodes.len());
    }
    nodes.push(Node::Delim {
        mark,
        left,
        ends,
        starts: Vec::new(),
    });
}

fn render(nodes: Vec<Node>) -> Vec<Span> {
    let mut depth = [0usize; 3];
    let mut out: Vec<Span> = Vec::new();
    let styled = |depth: &[usize; 3], code: bool| TextStyle {
        bold: depth[BOLD] > 0,
        italic: depth[ITALIC] > 0,
        strike: depth[STRIKE] > 0,
        code,
        underline: false,
    };
    let mut push = |span: Span| match (out.last_mut(), span) {
        (
            Some(Span::Text { text, style }),
            Span::Text {
                text: more,
                style: same,
            },
        ) if *style == same => text.push_str(&more),
        (_, span) => out.push(span),
    };
    for node in nodes {
        match node {
            Node::Text(text) => push(Span::Text {
                text,
                style: styled(&depth, false),
            }),
            Node::Span(mut span) => {
                if let Span::Text { style, .. }
                | Span::Link { style, .. }
                | Span::UserMention { style, .. }
                | Span::ChannelMention { style, .. }
                | Span::GroupMention { style, .. }
                | Span::Broadcast { style, .. } = &mut span
                {
                    let around = styled(&depth, style.code);
                    *style = TextStyle {
                        bold: around.bold || style.bold,
                        italic: around.italic || style.italic,
                        strike: around.strike || style.strike,
                        ..around
                    };
                }
                push(span);
            }
            Node::Delim {
                mark,
                left,
                ends,
                starts,
            } => {
                ends.iter().for_each(|s| depth[*s] -= 1);
                if left > 0 {
                    push(Span::Text {
                        text: mark.to_string().repeat(left),
                        style: styled(&depth, false),
                    });
                }
                starts.iter().for_each(|s| depth[*s] += 1);
            }
        }
    }
    out
}

/// Where a link or image leads.
struct Destination {
    /// Where its label's `]` is.
    close: usize,
    url: String,
    /// The first place after it.
    end: usize,
}

/// The destination of the link or image whose `[` is at `at`.
fn destination(chars: &[char], at: usize, to: usize, index: &Index) -> Option<Destination> {
    let close = index.pairs[at];
    let paren = close.checked_add(1)?;
    if close >= to || paren >= to || chars[paren] != '(' {
        return None;
    }
    let end = index.pairs[paren];
    if end >= to || end - paren > MAX_TARGET {
        return None;
    }
    super::step(end - paren);
    let target: String = chars[paren + 1..end].iter().collect();
    let target = target.trim();
    let (url, title) = target
        .split_once(char::is_whitespace)
        .unwrap_or((target, ""));
    let title = title.trim();
    if !title.is_empty() && !title.starts_with(['"', '\'']) {
        return None;
    }
    let url = url.strip_prefix('<').unwrap_or(url);
    let url = url.strip_suffix('>').unwrap_or(url).replace("&amp;", "&");
    (!url.is_empty()).then_some(Destination {
        close,
        url,
        end: end + 1,
    })
}

/// The link or image whose `[` is at `at`, and where it ends.
fn link(
    chars: &[char],
    at: usize,
    to: usize,
    index: &Index,
    names: &impl NameLookup,
    image: bool,
) -> Option<(Vec<Span>, usize)> {
    let Destination { close, url, end } = destination(chars, at, to, index)?;
    let label = spans(chars, at + 1, close, index, names, Links::Alt);
    // A scheme off the allow list is only its label, as in mrkdwn.
    if !link_scheme_allowed(&url) {
        return (!label.is_empty()).then_some((label, end));
    }
    let style = match label.first() {
        Some(Span::Text { style, .. }) => *style,
        _ => TextStyle::default(),
    };
    let mut text = crate::spans_text(&label);
    if text.trim().is_empty() {
        text = url.clone();
    }
    if !image && let Some((id, name)) = channel_of(&url, names) {
        return Some((vec![Span::ChannelMention { id, name, style }], end));
    }
    Some((vec![Span::Link { url, text, style }], end))
}

/// The channel a link to one of Slack's channels points at, when its name is known.
fn channel_of(url: &str, names: &impl NameLookup) -> Option<(String, String)> {
    let url = url::Url::parse(url).ok()?;
    let slack = url.scheme() == "https" && url.host_str()?.ends_with(".slack.com");
    let id = url.path().strip_prefix("/archives/")?.trim_end_matches('/');
    if !slack || id.contains('/') || url.query().is_some() {
        return None;
    }
    Some((id.to_string(), names.channel(id)?))
}

/// A `<...>` token of Slack's, or a `<https://...>` link.
fn token(inner: &[char], names: &impl NameLookup) -> Option<Span> {
    let head = inner.split(|c| *c == '|').next()?;
    let slack = matches!(head.first(), Some('@' | '#' | '!'));
    let address = head.contains(&':') && !head.iter().any(|c| c.is_whitespace());
    if !slack && !address {
        return None;
    }
    let token: String = std::iter::once(&'<').chain(inner).chain(&['>']).collect();
    let mut found = parse_mrkdwn(&token, names);
    let span = found.pop().filter(|_| found.is_empty())?;
    // What mrkdwn would not take shows as written.
    let written = matches!(&span, Span::Text { text, .. } if *text == token);
    (!written).then_some(span)
}
