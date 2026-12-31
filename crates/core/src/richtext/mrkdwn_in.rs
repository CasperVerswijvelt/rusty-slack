//! Mrkdwn and drafts to the document. Mrkdwn follows Slack's reading (markers only at word
//! edges, entities decoded); a draft's unescaped markers always count (they are paired by
//! [`super::mrkdwn_out`]), so a style may change inside a word.

use super::blocks::{split_tone, two_tone_name};
use super::mrkdwn_out::{DRAFT_BLOCK, DRAFT_ELEMENT, DRAFT_ESCAPED, DRAFT_MARK, DRAFT_UNDERLINE};
use super::{Broadcast, Doc, DocBlock, Inline, Mode, Style, normalize};
use crate::emoji_names::{standard, takes_two_tones};

/// A character and whether a backslash escaped it (drafts only).
type Ch = (char, bool);

impl Doc {
    /// The document of a message's mrkdwn text, for editing a message without blocks.
    pub fn from_mrkdwn(text: &str) -> Doc {
        let chars: Vec<Ch> = text.chars().map(|c| (c, false)).collect();
        parse_doc(&chars, Mode::Mrkdwn)
    }

    /// The document of a draft written by [`Doc::to_draft`]. A draft without
    /// [`DRAFT_MARK`] is plain text from before rich text and loads as that text, one
    /// paragraph per line.
    pub fn from_draft(draft: &str) -> Doc {
        if let Some(body) = draft.strip_prefix(DRAFT_MARK) {
            return parse_doc(&unescape(body), Mode::Draft);
        }
        if draft.is_empty() {
            return Doc::default();
        }
        let blocks = draft
            .split('\n')
            .map(|line| {
                DocBlock::Paragraph(normalize([Inline::Text {
                    text: line.to_string(),
                    style: Style::default(),
                }]))
            })
            .collect();
        Doc { blocks }
    }
}

fn unescape(s: &str) -> Vec<Ch> {
    let mut out = Vec::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match chars.peek() {
            // The underline marker comes out as an escaped [`DRAFT_UNDERLINE`].
            Some(&next)
                if c == '\\' && (DRAFT_ESCAPED.contains(&next) || next == DRAFT_UNDERLINE) =>
            {
                chars.next();
                out.push((next, true));
            }
            _ => out.push((c, false)),
        }
    }
    out
}

fn is(ch: Option<&Ch>, c: char) -> bool {
    ch == Some(&(c, false))
}

fn is_fence(chars: &[Ch], i: usize) -> bool {
    chars.len() >= i + 3 && chars[i..i + 3].iter().all(|ch| *ch == ('`', false))
}

fn text_of(chars: &[Ch], mode: Mode) -> String {
    let s: String = chars.iter().map(|(c, _)| c).collect();
    match mode {
        Mode::Mrkdwn => decode(&s),
        Mode::Draft => s,
    }
}

fn decode(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Code blocks between triple backticks (anywhere, as Slack reads them), lines around them.
fn parse_doc(chars: &[Ch], mode: Mode) -> Doc {
    let mut blocks = Vec::new();
    // Past a `>>>`: everything is quoted.
    let mut all = false;
    let mut start = 0;
    let mut after_fence = false;
    loop {
        let open = (start..chars.len()).find(|&j| is_fence(chars, j));
        let close = open.and_then(|o| (o + 3..chars.len()).find(|&j| is_fence(chars, j)));
        let (Some(open), Some(close)) = (open, close) else {
            let rest = &chars[start..];
            lines(rest, after_fence, false, mode, &mut all, &mut blocks);
            break;
        };
        let before = &chars[start..open];
        lines(before, after_fence, true, mode, &mut all, &mut blocks);
        let mut body = &chars[open + 3..close];
        if is(body.first(), '\n') {
            body = &body[1..];
        }
        if is(body.last(), '\n') {
            body = &body[..body.len() - 1];
        }
        blocks.push(DocBlock::Code {
            text: text_of(body, mode),
            border: all,
            language: None,
        });
        start = close + 3;
        after_fence = true;
    }
    Doc { blocks }
}

/// The lines of the text between fences. The line break right after a fence and the one
/// right before the next separate blocks; one break between two fences is both.
fn lines(
    seg: &[Ch],
    after: bool,
    before: bool,
    mode: Mode,
    all: &mut bool,
    blocks: &mut Vec<DocBlock>,
) {
    if seg.is_empty() {
        return;
    }
    let mut s = seg;
    let mut stripped = false;
    if after && is(s.first(), '\n') {
        s = &s[1..];
        stripped = true;
    }
    if before {
        if s.is_empty() && stripped {
            return;
        }
        if is(s.last(), '\n') {
            s = &s[..s.len() - 1];
        }
    }
    for line in s.split(|ch| *ch == ('\n', false)) {
        let rest = (mode == Mode::Mrkdwn && !*all)
            .then(|| triple_quote(line))
            .flatten();
        *all |= rest.is_some();
        // A `>>>` alone on its line adds nothing of its own.
        if rest.is_none_or(|r| !r.is_empty()) {
            line_block(rest.unwrap_or(line), mode, *all, blocks);
        }
    }
}

/// The line after its `>>>`, which quotes it and all that follows.
fn triple_quote(line: &[Ch]) -> Option<&[Ch]> {
    let mut rest = line;
    for _ in 0..3 {
        let n = if is(rest.first(), '>') {
            1
        } else if rest.iter().take(4).map(|c| c.0).eq("&gt;".chars()) {
            4
        } else {
            return None;
        };
        rest = &rest[n..];
    }
    Some(if rest.first().is_some_and(|c| c.0 == ' ') {
        &rest[1..]
    } else {
        rest
    })
}

/// The block a draft line kept as a token.
fn kept_block(line: &[Ch]) -> Option<DocBlock> {
    let close = line.iter().position(|ch| *ch == ('>', false))?;
    if !is(line.first(), '<') || close + 1 != line.len() {
        return None;
    }
    let inner = text_of(&line[1..close], Mode::Draft);
    let json = inner.strip_prefix(DRAFT_BLOCK)?.strip_prefix('|')?;
    serde_json::from_str(json).ok().map(DocBlock::Other)
}

fn line_block(line: &[Ch], mode: Mode, all: bool, blocks: &mut Vec<DocBlock>) {
    if mode == Mode::Draft
        && let Some(block) = kept_block(line)
    {
        blocks.push(block);
        return;
    }
    let quoted = if all {
        Some(line)
    } else {
        quote_body(line, mode)
    };
    let rest = quoted.unwrap_or(line);
    let border = quoted.is_some();
    if let Some((ordered, indent, number, content)) = list_marker(rest) {
        let item = inlines(content, mode);
        if let Some(DocBlock::List {
            ordered: o,
            indent: i,
            border: b,
            items,
            ..
        }) = blocks.last_mut()
            && (*o, *i, *b) == (ordered, indent, border)
        {
            items.push(item);
            return;
        }
        blocks.push(DocBlock::List {
            ordered,
            indent,
            offset: if ordered { number.saturating_sub(1) } else { 0 },
            border,
            items: vec![item],
        });
    } else if quoted.is_some() {
        blocks.push(DocBlock::Quote(inlines(rest, mode)));
    } else {
        blocks.push(DocBlock::Paragraph(inlines(line, mode)));
    }
}

/// The line after its quote marker (`>` or, in mrkdwn, `&gt;`, then one optional space).
fn quote_body(line: &[Ch], mode: Mode) -> Option<&[Ch]> {
    let n = if is(line.first(), '>') {
        1
    } else if mode == Mode::Mrkdwn && line.iter().take(4).map(|c| c.0).eq("&gt;".chars()) {
        4
    } else {
        return None;
    };
    let rest = &line[n..];
    Some(if rest.first().is_some_and(|c| c.0 == ' ') {
        &rest[1..]
    } else {
        rest
    })
}

/// A list item line: four spaces per indent, then `• ` (or Slack's nested `◦ `, `▪ `) or
/// `12. `. Gives (ordered, indent, number, content).
fn list_marker(line: &[Ch]) -> Option<(bool, u8, u32, &[Ch])> {
    let spaces = line.iter().take_while(|ch| **ch == (' ', false)).count();
    let indent = u8::try_from(spaces / 4).unwrap_or(u8::MAX);
    let rest = &line[spaces..];
    let space_at = |i: usize| rest.get(i).is_some_and(|c| c.0 == ' ');
    if ['•', '◦', '▪'].iter().any(|&b| is(rest.first(), b)) && space_at(1) {
        return Some((false, indent, 0, &rest[2..]));
    }
    let digits = rest
        .iter()
        .take_while(|(c, e)| !e && c.is_ascii_digit())
        .count();
    if (1..=9).contains(&digits) && is(rest.get(digits), '.') && space_at(digits + 1) {
        let number: String = rest[..digits].iter().map(|c| c.0).collect();
        return Some((true, indent, number.parse().ok()?, &rest[digits + 2..]));
    }
    None
}

/// Collects inlines, joining text of one style.
struct Acc {
    out: Vec<Inline>,
    buf: String,
    style: Style,
    mode: Mode,
}

impl Acc {
    fn new(mode: Mode) -> Self {
        Self {
            out: Vec::new(),
            buf: String::new(),
            style: Style::default(),
            mode,
        }
    }

    fn text(&mut self, s: &str, style: Style) {
        if style != self.style {
            self.flush();
            self.style = style;
        }
        self.buf.push_str(s);
    }

    fn flush(&mut self) {
        if self.buf.is_empty() {
            return;
        }
        let raw = std::mem::take(&mut self.buf);
        let text = match self.mode {
            Mode::Mrkdwn => decode(&raw),
            Mode::Draft => raw,
        };
        self.out.push(Inline::Text {
            text,
            style: self.style,
        });
    }

    fn push(&mut self, inline: Inline, style: Style) {
        match inline {
            // Already decoded: not through `buf`.
            Inline::Text { text, .. } => {
                self.flush();
                self.out.push(Inline::Text { text, style });
            }
            other => {
                self.flush();
                self.out.push(other);
            }
        }
    }

    fn finish(mut self) -> Vec<Inline> {
        self.flush();
        normalize(self.out)
    }
}

fn inlines(line: &[Ch], mode: Mode) -> Vec<Inline> {
    let mut acc = Acc::new(mode);
    match mode {
        Mode::Draft => draft_inlines(line, &mut acc),
        Mode::Mrkdwn => {
            let chars: Vec<char> = line.iter().map(|c| c.0).collect();
            let next = Next::new(&chars);
            mrkdwn_inlines(&chars, 0..chars.len(), Style::default(), &next, &mut acc);
        }
    }
    acc.finish()
}

/// A draft line: each unescaped marker turns its style on or off.
fn draft_inlines(line: &[Ch], acc: &mut Acc) {
    let mut style = Style::default();
    let mut i = 0;
    while i < line.len() {
        let (c, escaped) = line[i];
        if escaped && c == DRAFT_UNDERLINE {
            style.underline = !style.underline;
            i += 1;
            continue;
        }
        if !escaped {
            let flag = match c {
                '*' => Some(&mut style.bold),
                '_' => Some(&mut style.italic),
                '~' => Some(&mut style.strike),
                '`' => Some(&mut style.code),
                _ => None,
            };
            if let Some(flag) = flag {
                *flag = !*flag;
                i += 1;
                continue;
            }
            if c == '<'
                && let Some(end) = (i + 1..line.len()).find(|&j| line[j] == ('>', false))
            {
                let inner = &line[i + 1..end];
                let split = inner.iter().position(|ch| *ch == ('|', false));
                let head = text_of(&inner[..split.unwrap_or(inner.len())], Mode::Draft);
                let label = split.map(|s| text_of(&inner[s + 1..], Mode::Draft));
                if let Some(inline) = token(&head, label, Mode::Draft, style) {
                    acc.push(inline, style);
                    i = end + 1;
                    continue;
                }
            }
            if c == ':'
                && let Some((inline, len)) = emoji(&line[i..], Mode::Draft, style)
            {
                acc.push(inline, style);
                i += len;
                continue;
            }
        }
        let mut b = [0; 4];
        acc.text(c.encode_utf8(&mut b), style);
        i += 1;
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

/// For a line, the next index at or after each index of: a backtick, `>`, and a valid
/// closing `*`, `_`, `~` (after a non-space, not before a word character). Built once, so
/// an unmatched marker costs O(1).
struct Next([Vec<usize>; 5]);

const NONE: usize = usize::MAX;

impl Next {
    fn new(chars: &[char]) -> Self {
        let mut next = [(); 5].map(|_| vec![NONE; chars.len() + 1]);
        for j in (0..chars.len()).rev() {
            for v in next.iter_mut() {
                v[j] = v[j + 1];
            }
            let c = chars[j];
            let closes = j > 0
                && !chars[j - 1].is_whitespace()
                && chars.get(j + 1).is_none_or(|n| !is_word(*n));
            let slot = match c {
                '`' => Some(0),
                '>' => Some(1),
                '*' if closes => Some(2),
                '_' if closes => Some(3),
                '~' if closes => Some(4),
                _ => None,
            };
            if let Some(k) = slot {
                next[k][j] = j;
            }
        }
        Self(next)
    }

    fn find(&self, slot: usize, from: usize, hi: usize) -> Option<usize> {
        let j = *self.0[slot].get(from)?;
        (j < hi).then_some(j)
    }
}

/// Slack's reading of one mrkdwn line, recursing into styled runs.
fn mrkdwn_inlines(
    chars: &[char],
    range: std::ops::Range<usize>,
    style: Style,
    next: &Next,
    acc: &mut Acc,
) {
    let hi = range.end;
    let mut i = range.start;
    while i < hi {
        let c = chars[i];
        if c == '`'
            && let Some(end) = next.find(0, i + 1, hi)
            && end > i + 1
        {
            let body: String = chars[i + 1..end].iter().collect();
            acc.text(
                &body,
                Style {
                    code: true,
                    ..style
                },
            );
            i = end + 1;
            continue;
        }
        if c == '<'
            && let Some(end) = next.find(1, i + 1, hi)
        {
            let inner: String = chars[i + 1..end].iter().collect();
            let (head, label) = match inner.split_once('|') {
                Some((h, l)) => (h.to_string(), Some(decode(l))),
                None => (inner.clone(), None),
            };
            if let Some(inline) = token(&head, label, Mode::Mrkdwn, style) {
                acc.push(inline, style);
                i = end + 1;
                continue;
            }
        }
        if let Some(slot) = ['*', '_', '~'].iter().position(|&m| m == c)
            && (i == 0 || !is_word(chars[i - 1]))
            && i + 1 < hi
            && !chars[i + 1].is_whitespace()
            && chars[i + 1] != c
            && let Some(end) = next.find(slot + 2, i + 2, hi)
        {
            let mut inner = style;
            match c {
                '*' => inner.bold = true,
                '_' => inner.italic = true,
                _ => inner.strike = true,
            }
            mrkdwn_inlines(chars, i + 1..end, inner, next, acc);
            i = end + 1;
            continue;
        }
        if c == ':' {
            let rest: Vec<Ch> = chars[i..hi].iter().take(64).map(|&c| (c, false)).collect();
            let glued = |c: Option<&char>| c.is_some_and(|&c| is_word(c) || c == '_');
            let before = i.checked_sub(1).and_then(|b| chars.get(b));
            if let Some((inline, len)) = emoji(&rest, Mode::Mrkdwn, style)
                && !(unknown_word(&inline) && (glued(before) || glued(chars.get(i + len))))
            {
                acc.push(inline, style);
                i += len;
                continue;
            }
        }
        let mut b = [0; 4];
        acc.text(c.encode_utf8(&mut b), style);
        i += 1;
    }
}

/// An emoji that may be text in a language written without spaces: not standard and not all
/// ASCII, so maybe custom. The parser does not know the custom ones.
fn unknown_word(inline: &Inline) -> bool {
    matches!(inline, Inline::Emoji { name, .. } if !name.is_ascii() && standard(name).is_none())
}

/// The element a `<...>` token stands for; `head` is before the first `|`. `None` leaves
/// the token as text.
fn token(head: &str, label: Option<String>, mode: Mode, style: Style) -> Option<Inline> {
    let id = |rest: Option<&str>| {
        rest.filter(|id| {
            !id.is_empty()
                && id
                    .bytes()
                    .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        })
        .map(str::to_string)
    };
    if mode == Mode::Draft && head == DRAFT_ELEMENT {
        return serde_json::from_str(&label?).ok().map(Inline::Other);
    }
    if let Some(id) = id(head.strip_prefix('@')) {
        return Some(Inline::User(id, style));
    }
    if let Some(id) = id(head.strip_prefix('#')) {
        return Some(Inline::Channel(id, style));
    }
    if let Some(cmd) = head.strip_prefix('!') {
        if let Some(id) = id(cmd.strip_prefix("subteam^")) {
            return Some(Inline::Group(id, style));
        }
        if let Some(b) = Broadcast::from_word(cmd) {
            return Some(Inline::Broadcast(b, style));
        }
        // Another special token (a date) shows its label.
        return match (mode, label) {
            (Mode::Mrkdwn, Some(text)) => Some(Inline::Text { text, style }),
            _ => None,
        };
    }
    if head.contains(':') && !head.contains(char::is_whitespace) {
        let url = match mode {
            Mode::Mrkdwn => decode(head),
            Mode::Draft => head.to_string(),
        };
        return Some(Inline::Link {
            text: label.filter(|l| !l.is_empty() && *l != url),
            url,
            style,
        });
    }
    None
}

/// `:name:` with an optional `:skin-tone-N:` after it, at the start of `rest`, and its
/// length in chars. In mrkdwn a name must be a standard emoji or hold a letter, so a time
/// such as `10:30:00` stays text.
fn emoji(rest: &[Ch], mode: Mode, style: Style) -> Option<(Inline, usize)> {
    let name_len = rest[1..]
        .iter()
        .take_while(|(c, e)| {
            !e && ((c.is_alphanumeric() && !c.is_uppercase())
                || matches!(c, '_' | '+' | '-' | '\''))
        })
        .count();
    if name_len == 0 || !is(rest.get(name_len + 1), ':') {
        return None;
    }
    let name: String = rest[1..=name_len].iter().map(|c| c.0).collect();
    let known = standard(&name).is_some() || name.chars().any(char::is_alphabetic);
    if mode == Mode::Mrkdwn && !known {
        return None;
    }
    let mut len = name_len + 2;
    let tone_at = |at: usize| {
        let w = rest.get(at..at + 13)?;
        if w.iter().any(|c| c.1) {
            return None;
        }
        let w: String = w.iter().map(|c| c.0).collect();
        split_tone(&format!("x::{}", w.strip_prefix(':')?.strip_suffix(':')?)).1
    };
    let mut name = name;
    let mut tone = tone_at(len);
    if let Some(first) = tone {
        len += 13;
        if let Some(second) = tone_at(len).filter(|_| takes_two_tones(&name)) {
            len += 13;
            name = two_tone_name(&name, [first, second]);
            tone = None;
        }
    }
    Some((
        Inline::Emoji {
            name,
            skin_tone: tone,
            style,
        },
        len,
    ))
}
