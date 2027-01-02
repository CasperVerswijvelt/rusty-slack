//! Slack mrkdwn to spans.

use crate::custom_emoji::CustomTarget;
use crate::emoji_names;
use crate::media::MediaKey;
use crate::said::{UNKNOWN_CHANNEL, UNKNOWN_USER};
use std::hash::{Hash, Hasher};
use std::ops::Range;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub code: bool,
    /// Never set by mrkdwn: only a message's `rich_text` says so.
    pub underline: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Span {
    Text {
        text: String,
        style: TextStyle,
    },
    CodeBlock(String),
    /// The spans up to the next [`Span::QuoteEnd`] are a quote. Quotes do not nest.
    QuoteStart,
    QuoteEnd,
    Link {
        url: String,
        text: String,
        style: TextStyle,
    },
    UserMention {
        id: String,
        name: String,
        /// The mention is of the signed-in user.
        is_self: bool,
        style: TextStyle,
    },
    ChannelMention {
        id: String,
        name: String,
        style: TextStyle,
    },
    /// A user group; `name` is its handle, without the `@`.
    GroupMention {
        id: String,
        name: String,
        /// You are in the group.
        is_self: bool,
        style: TextStyle,
    },
    /// `@here`, `@channel` or `@everyone`: `name` is without the `@`. Styled like a mention of you.
    Broadcast {
        name: String,
        style: TextStyle,
    },
    Emoji(EmojiRef),
}

impl Span {
    /// The first and last character it shows on its line; none for what breaks the line.
    pub fn edges(&self) -> (Option<char>, Option<char>) {
        let ends = |sign: Option<char>, text: &str| {
            let first = sign.or_else(|| text.chars().next());
            (first, text.chars().next_back().or(sign))
        };
        match self {
            Span::Text { text, .. } | Span::Link { text, .. } => ends(None, text),
            Span::UserMention { name, .. }
            | Span::GroupMention { name, .. }
            | Span::Broadcast { name, .. } => ends(Some('@'), name),
            Span::ChannelMention { name, .. } => ends(Some('#'), name),
            Span::Emoji(_) => (Some(':'), Some(':')),
            Span::QuoteStart | Span::QuoteEnd | Span::CodeBlock(_) => (None, None),
        }
    }
}

/// An emoji in text or in a reaction. `name` is Slack's, without colons and with
/// any skin tone (`+1::skin-tone-3`). A standard emoji has `unicode`; a custom one has
/// `custom`, its image. Neither: unknown, drawn as `:name:`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmojiRef {
    pub name: String,
    pub unicode: Option<String>,
    pub custom: Option<MediaKey>,
}

impl EmojiRef {
    /// The emoji as text: its character, or `:name:` without one (custom and unknown).
    pub fn as_text(&self) -> String {
        let code = || format!(":{}:", self.name);
        self.unicode.clone().unwrap_or_else(code)
    }
}

/// Whether a message's text begins as running text, so that a name fits in front of it: not
/// empty, and not opening with a code block, a quote or a list.
pub fn starts_with_paragraph(spans: &[Span]) -> bool {
    match spans.first() {
        None | Some(Span::CodeBlock(_) | Span::QuoteStart) => false,
        Some(Span::Text { text, .. }) => {
            let t = text.trim_start_matches(' ');
            let number = t.trim_start_matches(|c: char| c.is_ascii_digit());
            !(t.starts_with(['\n', '•', '◦', '▪'])
                || (number.len() < t.len() && number.starts_with(". ")))
        }
        Some(_) => true,
    }
}

/// `spans` for a one-line preview: no quote or code boxes, which `max_lines` cannot cut, and
/// line breaks as spaces.
pub fn one_line(spans: &[Span]) -> Vec<Span> {
    let flat = |t: &str| t.trim_end_matches('\n').replace('\n', " ");
    let mut out = Vec::with_capacity(spans.len());
    let gap = |out: &mut Vec<Span>| {
        if !out.is_empty() {
            out.push(Span::Text {
                text: " ".into(),
                style: TextStyle::default(),
            });
        }
    };
    for span in spans {
        match span {
            Span::QuoteStart | Span::QuoteEnd => gap(&mut out),
            Span::CodeBlock(code) => {
                gap(&mut out);
                out.push(Span::Text {
                    text: flat(code),
                    style: TextStyle {
                        code: true,
                        ..TextStyle::default()
                    },
                });
                gap(&mut out);
            }
            Span::Text { text, style } => out.push(Span::Text {
                text: text.replace('\n', " "),
                style: *style,
            }),
            other => out.push(other.clone()),
        }
    }
    out
}

/// The standard emoji for a Slack emoji name, such as a reaction's.
pub fn emoji_ref(name: &str) -> EmojiRef {
    emoji_ref_with(name, |_| None)
}

/// Emoji `name`, with or without its colons, as Slack's writes take it: `:name:`, `:name::skin-tone-3:`.
/// Empty stays empty.
pub(crate) fn emoji_code(name: &str) -> String {
    match name.trim().trim_matches(':') {
        "" => String::new(),
        name => format!(":{name}:"),
    }
}

/// The emoji for `name`; `custom` looks up the name without skin tone among custom emoji,
/// which win over standard ones.
pub(crate) fn emoji_ref_with(
    name: &str,
    custom: impl FnOnce(&str) -> Option<CustomTarget>,
) -> EmojiRef {
    let (base, tones) = match name.split_once("::") {
        Some((base, tones)) => (base, tones.split("::").map(skin_tone).collect()),
        None => (name, None),
    };
    let tones: Vec<u8> = tones.unwrap_or_default();
    let unicode = |name: &str| emoji_names::with_tones(name, &tones).map(str::to_string);
    let (unicode, custom) = match custom(base) {
        Some(CustomTarget::Image(key)) => (None, Some(key)),
        Some(CustomTarget::Standard(target)) => (unicode(&target), None),
        None => (unicode(base), None),
    };
    EmojiRef {
        name: name.to_string(),
        unicode,
        custom,
    }
}

/// `skin-tone-2` to `skin-tone-6`, as its number.
fn skin_tone(s: &str) -> Option<u8> {
    let n = s.strip_prefix("skin-tone-")?.parse().ok()?;
    (2..=6).contains(&n).then_some(n)
}

/// A user id's hash: small to keep per row. Two users with one hash only cost a build.
pub type UserMark = u64;

/// Stands for all users, for what any one of them can change.
pub(crate) const ANY_USER: UserMark = 0;

pub(crate) fn user_mark(id: &str) -> UserMark {
    let mut hash = std::hash::DefaultHasher::new();
    id.hash(&mut hash);
    hash.finish()
}

pub trait NameLookup {
    /// What `build` makes, and every user it asked about, known or not: it stays right until
    /// one of them changes. `None`: not known, any change may show.
    fn noting<R>(&self, build: impl FnOnce() -> R) -> (R, Option<Box<[UserMark]>>) {
        (build(), None)
    }
    /// The users changed since `generation` of them; `None` when that is not known.
    fn changed_since(&self, _generation: u64) -> Option<Vec<UserMark>> {
        None
    }
    /// The names of user `id` besides the one [`NameLookup::user`] gives.
    fn aliases(&self, _id: &str) -> Vec<String> {
        Vec::new()
    }
    fn user(&self, id: &str) -> Option<String>;
    /// [`NameLookup::user`], never the id.
    fn user_or_unknown(&self, id: &str) -> String {
        self.user(id).unwrap_or_else(|| UNKNOWN_USER.into())
    }
    fn channel(&self, id: &str) -> Option<String>;
    /// What a conversation of any kind is called, without `#`.
    fn conversation(&self, id: &str) -> Option<String> {
        self.channel(id)
    }
    /// The handle of user group `id`, and whether you are in it.
    fn group(&self, _id: &str) -> Option<(String, bool)> {
        None
    }
    /// The clock times are written in.
    fn clock(&self) -> crate::display::HourClock {
        Default::default()
    }
    /// The zone dates are written in: your own.
    fn zone(&self) -> chrono_tz::Tz {
        chrono_tz::Tz::UTC
    }
    /// The time, in unix seconds, that "today" and "ago" count from.
    fn now(&self) -> i64 {
        crate::saved::now_secs()
    }
    /// The signed-in user's id.
    fn me(&self) -> Option<&str> {
        None
    }
    /// What a search writes to mean this user.
    fn search_name(&self, _id: &str) -> Option<String> {
        None
    }
    /// The user's other name, for the line under the shown one.
    fn second_name(&self, _id: &str) -> Option<String> {
        None
    }
    /// The user's profile image URL.
    fn avatar(&self, _id: &str) -> Option<String> {
        None
    }
    /// Whether the user is a bot or app.
    fn is_bot(&self, _id: &str) -> bool {
        false
    }
    /// The user's status, when it has an emoji and has not ended (D10).
    fn status(&self, _id: &str) -> Option<crate::StatusChip> {
        None
    }
    /// What custom emoji `name` (no colons, no skin tone) shows; `None` when not custom.
    fn custom_emoji(&self, _name: &str) -> Option<CustomTarget> {
        None
    }
    /// The user id of who pinned message `ts` of `channel`, when known.
    fn pinner(&self, _channel: &str, _ts: &str) -> Option<String> {
        None
    }
}

pub fn parse_mrkdwn(text: &str, names: &impl NameLookup) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Out::default();
    let closers = Closers::new(&chars);
    parse(
        &chars,
        0..chars.len(),
        TextStyle::default(),
        names,
        &closers,
        &mut out,
    );
    if out.quote.is_some() {
        out.push(Span::QuoteEnd);
    }
    out.flush(TextStyle::default());
    out.spans
}

/// The quote marker at the start of `rest`, a line: its length with the space after it, and
/// whether it quotes all that follows (`>>>`). Slack sends `>` as `&gt;`.
fn quote_marker(rest: &[char]) -> Option<(usize, bool)> {
    let one = |at: usize| match rest.get(at..)? {
        ['>', ..] => Some(at + 1),
        ['&', 'g', 't', ';', ..] => Some(at + 4),
        _ => None,
    };
    let first = one(0)?;
    let three = one(first).and_then(one);
    let mut len = three.unwrap_or(first);
    len += usize::from(rest.get(len) == Some(&' '));
    if three.is_some() {
        len += usize::from(rest.get(len) == Some(&'\n'));
    }
    Some((len, three.is_some()))
}

#[derive(Default)]
struct Out {
    spans: Vec<Span>,
    buf: String,
    buf_style: TextStyle,
    /// Inside a quote; true when it runs to the end.
    quote: Option<bool>,
}

impl Out {
    fn text(&mut self, s: &str, style: TextStyle) {
        if self.buf_style != style {
            self.flush(self.buf_style);
            self.buf_style = style;
        }
        self.buf.push_str(s);
    }
    fn flush(&mut self, _style: TextStyle) {
        if self.buf.is_empty() {
            return;
        }
        let text = unescape(&std::mem::take(&mut self.buf));
        self.spans.push(Span::Text {
            text,
            style: self.buf_style,
        });
    }
    fn push(&mut self, span: Span) {
        self.flush(self.buf_style);
        self.spans.push(span);
    }
}

pub(crate) fn unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

fn parse(
    chars: &[char],
    range: Range<usize>,
    style: TextStyle,
    names: &impl NameLookup,
    closers: &Closers,
    out: &mut Out,
) {
    let hi = range.end;
    let mut i = range.start;
    while i < hi {
        let c = chars[i];
        let rest = &chars[i..hi];
        let line_start = i == 0 || chars[i - 1] == '\n';
        if line_start
            && out.quote.is_none()
            && let Some((len, all)) = quote_marker(rest)
        {
            // The quote is a block of its own: the line break before it is not drawn.
            if out.buf.ends_with('\n') {
                out.buf.pop();
            }
            out.push(Span::QuoteStart);
            out.quote = Some(all);
            i += len;
            continue;
        }
        if c == '\n' && out.quote == Some(false) {
            match quote_marker(&chars[i + 1..hi]) {
                Some((len, all)) => {
                    out.text("\n", style);
                    out.quote = Some(all);
                    i += 1 + len;
                }
                None => {
                    out.push(Span::QuoteEnd);
                    out.quote = None;
                    i += 1;
                }
            }
            continue;
        }
        if rest.starts_with(&['`', '`', '`']) {
            if let Some(end) = closers.find(Pat::Fence, i + 3, hi) {
                let body: String = chars[i + 3..end].iter().collect();
                let body = body.strip_prefix('\n').unwrap_or(&body);
                out.push(Span::CodeBlock(unescape(body)));
                i = end + 3;
                continue;
            }
        } else if c == '`'
            && let Some(end) = closers.find(Pat::Tick, i + 1, hi)
            && end > i + 1
        {
            let body: String = chars[i + 1..end].iter().collect();
            out.text(
                &body,
                TextStyle {
                    code: true,
                    ..style
                },
            );
            i = end + 1;
            continue;
        } else if c == '<'
            && let Some(end) = closers.find(Pat::Gt, i + 1, hi)
            // Slack escapes a `<` in a token: with one, this is no start of a token.
            && closers.find(Pat::Lt, i + 1, end).is_none()
        {
            let inner: String = chars[i + 1..end].iter().collect();
            if let Some(span) = token(&inner, names, style) {
                match span {
                    Span::Text { text, .. } => out.text(&text, style),
                    other => out.push(other),
                }
                i = end + 1;
                continue;
            }
        } else if matches!(c, '*' | '_' | '~')
            && let Some(end) = closers.closing(chars, i, hi)
        {
            let mut inner = style;
            match c {
                '*' => inner.bold = true,
                '_' => inner.italic = true,
                _ => inner.strike = true,
            }
            parse(chars, i + 1..end, inner, names, closers, out);
            i = end + 1;
            continue;
        } else if c == ':'
            && let Some((span, len)) = emoji(rest, names)
        {
            out.push(span);
            i += len;
            continue;
        }
        let mut b = [0; 4];
        out.text(c.encode_utf8(&mut b), style);
        i += 1;
    }
}

/// For each marker, the first valid closing position at or after each index, on the same
/// line. Built once per text, so an unmatched marker costs O(1) instead of a scan.
struct Closers {
    next: [Vec<usize>; 3],
    /// First start index at or after each index of a backtick, a fence, `>` and `<`.
    lit: [Vec<usize>; 4],
}

#[derive(Clone, Copy)]
enum Pat {
    Tick,
    Fence,
    Gt,
    Lt,
}

const NONE: usize = usize::MAX;

fn marker_slot(c: char) -> Option<usize> {
    ['*', '_', '~'].iter().position(|&m| m == c)
}

impl Closers {
    fn new(chars: &[char]) -> Self {
        let mut next = [(); 3].map(|_| vec![NONE; chars.len() + 1]);
        let mut cur = [NONE; 3];
        for j in (0..chars.len()).rev() {
            if chars[j] == '\n' {
                cur = [NONE; 3];
            } else if let Some(k) = marker_slot(chars[j])
                && j > 0
                && !chars[j - 1].is_whitespace()
                && chars.get(j + 1).is_none_or(|c| !is_word(*c))
            {
                cur[k] = j;
            }
            for k in 0..3 {
                next[k][j] = cur[k];
            }
        }
        let mut lit = [(); 4].map(|_| vec![NONE; chars.len() + 1]);
        for j in (0..chars.len()).rev() {
            for v in &mut lit {
                v[j] = v[j + 1];
            }
            if chars[j] == '`' {
                lit[0][j] = j;
                if chars[j..].starts_with(&['`', '`', '`']) {
                    lit[1][j] = j;
                }
            }
            if chars[j] == '>' {
                lit[2][j] = j;
            }
            if chars[j] == '<' {
                lit[3][j] = j;
            }
        }
        Self { next, lit }
    }

    /// Start of the first `pat` at or after `from` that ends before `hi`.
    fn find(&self, pat: Pat, from: usize, hi: usize) -> Option<usize> {
        let (k, len) = match pat {
            Pat::Tick => (0, 1),
            Pat::Fence => (1, 3),
            Pat::Gt => (2, 1),
            Pat::Lt => (3, 1),
        };
        let j = *self.lit[k].get(from)?;
        (j != NONE && j + len <= hi).then_some(j)
    }

    /// Index of the marker closing the one at `open`, on the same line and before `hi`.
    fn closing(&self, chars: &[char], open: usize, hi: usize) -> Option<usize> {
        let m = chars[open];
        if open > 0 && is_word(chars[open - 1]) {
            return None;
        }
        if open + 1 >= hi || chars[open + 1].is_whitespace() || chars[open + 1] == m {
            return None;
        }
        let j = *self.next[marker_slot(m)?].get(open + 2)?;
        (j < hi).then_some(j)
    }
}

/// The span of a `<...>` token; a mention or link takes the `style` around it.
fn token(inner: &str, names: &impl NameLookup, style: TextStyle) -> Option<Span> {
    let (head, label) = match inner.split_once('|') {
        Some((h, l)) => (h, Some(l)),
        None => (inner, None),
    };
    if let Some(id) = head.strip_prefix('@') {
        let label = label.filter(|l| !l.is_empty()).map(str::to_string);
        let name = names.user(id).or(label);
        return Some(Span::UserMention {
            is_self: names.me() == Some(id),
            id: id.into(),
            name: name.unwrap_or_else(|| UNKNOWN_USER.into()),
            style,
        });
    }
    if let Some(id) = head.strip_prefix('#') {
        let label = label.filter(|l| !l.is_empty()).map(str::to_string);
        let name = names.channel(id).or(label);
        return Some(Span::ChannelMention {
            id: id.into(),
            name: name.unwrap_or_else(|| UNKNOWN_CHANNEL.into()),
            style,
        });
    }
    if let Some(cmd) = head.strip_prefix('!') {
        if let Some(date) = cmd.strip_prefix("date^") {
            return Some(crate::date_token::span(date, label, names, style));
        }
        if matches!(cmd, "here" | "channel" | "everyone") {
            return Some(Span::Broadcast {
                name: cmd.into(),
                style,
            });
        }
        if let Some(id) = cmd.strip_prefix("subteam^") {
            return Some(crate::groups::mention(id, label, names, style));
        }
        let text = match label {
            Some(l) => l.to_string(),
            None if cmd.contains('^') => return None,
            None => format!("@{cmd}"),
        };
        return Some(Span::Text {
            text,
            style: TextStyle::default(),
        });
    }
    if head.contains(':') && !head.contains(char::is_whitespace) {
        let url = unescape(head);
        let text = label.map(unescape).unwrap_or_else(|| url.clone());
        // A scheme off the allow list (`javascript:`, `file:`, app schemes) is only text.
        if !crate::richtext::link_scheme_allowed(&url) {
            return Some(Span::Text {
                text,
                style: TextStyle::default(),
            });
        }
        return Some(Span::Link { url, text, style });
    }
    None
}

/// Text as sent: no markup and no emoji codes, only Slack's escapes undone.
pub(crate) fn parse_literal(text: &str) -> Vec<Span> {
    let mut out = Out::default();
    out.text(text, TextStyle::default());
    out.flush(TextStyle::default());
    out.spans
}

/// A Block Kit `plain_text`: no markup but `:name:` emoji.
pub(crate) fn parse_plain(text: &str, names: &impl NameLookup) -> Vec<Span> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Out::default();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == ':'
            && let Some((span, len)) = emoji(&chars[i..], names)
        {
            out.push(span);
            i += len;
        } else {
            out.text(chars[i].encode_utf8(&mut [0; 4]), TextStyle::default());
            i += 1;
        }
    }
    out.flush(TextStyle::default());
    out.spans
}

pub(crate) fn emoji(rest: &[char], names: &impl NameLookup) -> Option<(Span, usize)> {
    let name_len = rest[1..]
        .iter()
        .take_while(|c| c.is_alphanumeric() || matches!(c, '_' | '+' | '-'))
        .count();
    if name_len == 0 || rest.get(name_len + 1) != Some(&':') {
        return None;
    }
    let base: String = rest[1..=name_len].iter().collect();
    let mut len = name_len + 2;
    // Skin tones follow as `:skin-tone-N:`, which Slack names `base::skin-tone-N`.
    let tone_at = |at: usize| {
        let tail: String = rest.get(at..)?.iter().take(13).collect();
        let tone = tail.strip_prefix(':')?.strip_suffix(':')?;
        skin_tone(tone).map(|_| tone.to_string())
    };
    let mut name = base.clone();
    if let Some(first) = tone_at(len) {
        name = format!("{base}::{first}");
        len += 13;
        if let Some(second) = tone_at(len).filter(|_| emoji_names::takes_two_tones(&base)) {
            name = format!("{name}::{second}");
            len += 13;
        }
    }
    let e = emoji_ref_with(&name, |base| names.custom_emoji(base));
    (e.unicode.is_some() || e.custom.is_some()).then_some((Span::Emoji(e), len))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoNames;

    impl NameLookup for NoNames {
        fn user(&self, _: &str) -> Option<String> {
            None
        }
        fn channel(&self, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn an_emoji_as_text_is_its_character_or_its_code() {
        let custom = |name: &str| match name {
            "party" => Some(CustomTarget::Image(MediaKey("u".into()))),
            "yes" => Some(CustomTarget::Standard("+1".into())),
            _ => None,
        };
        for (name, want) in [
            ("+1", "\u{1f44d}"),
            ("+1::skin-tone-3", "\u{1f44d}\u{1f3fc}"),
            ("party", ":party:"),
            ("yes", "\u{1f44d}"),
            ("nope", ":nope:"),
        ] {
            assert_eq!(emoji_ref_with(name, custom).as_text(), want, "{name}");
        }
    }

    /// The spans, one short word each.
    fn shape(raw: &str) -> Vec<String> {
        parse_mrkdwn(raw, &NoNames)
            .into_iter()
            .map(|s| match s {
                Span::QuoteStart => "[".into(),
                Span::QuoteEnd => "]".into(),
                Span::Text { text, style } if style.bold => format!("b:{text}"),
                Span::Text { text, .. } => text,
                Span::CodeBlock(code) => format!("code:{code}"),
                Span::Link { text, .. } => format!("link:{text}"),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn quoted_lines_join_in_one_quote() {
        for (raw, want) in [
            ("&gt; one", vec!["[", "one", "]"]),
            ("> one", vec!["[", "one", "]"]),
            ("&gt;one\n&gt; two", vec!["[", "one\ntwo", "]"]),
            ("a\n&gt; b\nc", vec!["a", "[", "b", "]", "c"]),
            ("a\n\n&gt; b\n\nc", vec!["a\n", "[", "b", "]", "\nc"]),
            ("&gt; a\n&gt;\n&gt; b", vec!["[", "a\n\nb", "]"]),
            ("&gt; ", vec!["[", "]"]),
            ("a &gt; b", vec!["a > b"]),
            ("&gt; *bold* x", vec!["[", "b:bold", " x", "]"]),
            ("&gt; <https://e.com|site>", vec!["[", "link:site", "]"]),
            ("&gt; • one\n&gt; • two", vec!["[", "• one\n• two", "]"]),
        ] {
            assert_eq!(shape(raw), want, "{raw:?}");
        }
    }

    #[test]
    fn three_markers_quote_the_rest() {
        for (raw, want) in [
            ("&gt;&gt;&gt; a\nb\n\nc", vec!["[", "a\nb\n\nc", "]"]),
            ("x\n&gt;&gt;&gt;\na\nb", vec!["x", "[", "a\nb", "]"]),
            ("&gt; a\n&gt;&gt;&gt; b\nc", vec!["[", "a\nb\nc", "]"]),
            (">>> a\n&gt; b", vec!["[", "a\n> b", "]"]),
        ] {
            assert_eq!(shape(raw), want, "{raw:?}");
        }
    }

    #[test]
    fn code_keeps_its_markers() {
        assert_eq!(shape("```a\n&gt; b```"), vec!["code:a\n> b"]);
        assert_eq!(shape("`&gt; b`"), vec!["> b"]);
        assert_eq!(
            shape("&gt; ```a\nb``` c\nd"),
            vec!["[", "code:a\nb", " c", "]", "d"]
        );
        assert_eq!(shape("```x```\n&gt; q"), vec!["code:x", "[", "q", "]"]);
    }

    #[test]
    fn only_running_text_starts_a_paragraph() {
        let first = |raw: &str| starts_with_paragraph(&parse_mrkdwn(raw, &NoNames));
        for raw in ["hello", "*bold* start", "<!here> look", "2024 was long"] {
            assert!(first(raw), "{raw}");
        }
        for raw in [
            "",
            "```x```",
            "&gt; quoted",
            "• one",
            "1. one",
            "    ◦ nested",
        ] {
            assert!(!first(raw), "{raw:?}");
        }
    }

    #[test]
    fn a_one_line_preview_has_no_boxes_or_breaks() {
        let spans = parse_mrkdwn("&gt; quoted\nmore\n```a\nb```\nafter", &NoNames);
        let line = one_line(&spans);
        let words: String = line
            .iter()
            .map(|s| match s {
                Span::Text { text, .. } => text.as_str(),
                other => panic!("{other:?}"),
            })
            .collect();
        assert!(!words.contains('\n'), "{words:?}");
        let said: Vec<_> = words.split_whitespace().collect();
        assert_eq!(said, ["quoted", "more", "a", "b", "after"]);
    }
}
