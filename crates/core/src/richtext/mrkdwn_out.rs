//! The document as mrkdwn (the text Slack shows for the same blocks) and as a draft.

use super::blocks::inline_in;
use super::{Doc, DocBlock, Inline, Mode, Out, Style, group_lists, split_lines};
use serde_json::Value;
use slack_api::RichTextInline;

/// Starts every draft in the rich format; a draft without it is plain text from before.
pub(super) const DRAFT_MARK: char = '\u{1}';

/// The heads of the tokens a draft keeps an element it does not edit in: `<head|its JSON>`,
/// inline or a line of its own.
pub(super) const DRAFT_ELEMENT: &str = "!element";
pub(super) const DRAFT_BLOCK: &str = "!block";

/// Characters a draft writes after a backslash to keep them literal. `.` and `|` are escaped
/// only where they would mean something (a list number, a link label).
pub(super) const DRAFT_ESCAPED: &[char] = &['\\', '*', '_', '~', '`', '<', '>', ':', '•', '.', '|'];

/// Marker characters in nesting order: bold, italic, strike, code.
const MARKS: [char; 4] = ['*', '_', '~', '`'];

impl Doc {
    /// The mrkdwn Slack shows for the same blocks: `*bold*`, `_italic_`, `~strike~`,
    /// `` `code` ``, code blocks in triple backticks, quote lines after `&gt; `, list items
    /// as `• ` and `1. ` lines (four spaces per indent), `<url|label>`, `<@U..>`, `<#C..>`,
    /// `<!subteam^S..>`, `<!here>`, `:name::skin-tone-N:`; `&`, `<` and `>` escaped;
    /// underline dropped. Leading and trailing blank paragraphs are left out.
    pub fn to_mrkdwn(&self) -> String {
        write(self.trimmed(), Mode::Mrkdwn)
    }

    /// The draft text of the document (D2): mrkdwn with every literal marker escaped by a
    /// backslash and no entities, after [`DRAFT_MARK`]. [`Doc::from_draft`] gives the
    /// document back without underline. Empty for an empty document.
    pub fn to_draft(&self) -> String {
        if self.is_empty() {
            return String::new();
        }
        let mut out = String::from(DRAFT_MARK);
        out.push_str(&write(&self.blocks, Mode::Draft));
        out
    }
}

fn write(blocks: &[DocBlock], mode: Mode) -> String {
    let quote = match mode {
        Mode::Mrkdwn => "&gt; ",
        Mode::Draft => "> ",
    };
    let mut lines: Vec<String> = Vec::new();
    for out in group_lists(blocks) {
        match out {
            Out::List(run) => {
                for (n, item) in run.items.iter().enumerate() {
                    let mut line = String::new();
                    if run.border {
                        line.push_str(quote);
                    }
                    line.push_str(&"    ".repeat(run.indent.into()));
                    if run.ordered {
                        line.push_str(&format!("{}. ", u64::from(run.offset) + n as u64 + 1));
                    } else {
                        line.push_str("• ");
                    }
                    line.push_str(&write_line(item, mode));
                    lines.push(line);
                }
            }
            Out::Block(DocBlock::Paragraph(inlines)) => {
                for line in split_lines(inlines.iter().cloned()) {
                    lines.push(guard_number(write_line(&line, mode), mode));
                }
            }
            Out::Block(DocBlock::Quote(inlines)) => {
                for line in split_lines(inlines.iter().cloned()) {
                    lines.push(format!(
                        "{quote}{}",
                        guard_number(write_line(&line, mode), mode)
                    ));
                }
            }
            Out::Block(DocBlock::Code { text, .. }) => {
                let edge = |b: bool| if b { "\n" } else { "" };
                lines.push(format!(
                    "```{}{}{}```",
                    edge(text.starts_with('\n')),
                    escape(text, mode),
                    edge(text.ends_with('\n'))
                ));
            }
            Out::Block(DocBlock::Other(v)) if mode == Mode::Draft => {
                lines.push(kept_token(DRAFT_BLOCK, v));
            }
            Out::Block(DocBlock::Other(v)) => {
                let inlines: Vec<Inline> = v
                    .get("elements")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|e| serde_json::from_value::<RichTextInline>(e.clone()).ok())
                    .map(|e| inline_in(&e))
                    .collect();
                lines.push(write_line(&inlines, mode));
            }
            Out::Block(DocBlock::List { .. }) => unreachable!("lists are grouped"),
        }
    }
    lines.join("\n")
}

fn escape(text: &str, mode: Mode) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match (mode, c) {
            (Mode::Mrkdwn, '&') => out.push_str("&amp;"),
            (Mode::Mrkdwn, '<') => out.push_str("&lt;"),
            (Mode::Mrkdwn, '>') => out.push_str("&gt;"),
            (Mode::Draft, c) if DRAFT_ESCAPED.contains(&c) && !matches!(c, '.' | '|') => {
                out.push('\\');
                out.push(c);
            }
            (_, c) => out.push(c),
        }
    }
    out
}

/// The draft token of element `v`.
fn kept_token(head: &str, v: &Value) -> String {
    format!("<{head}|{}>", escape_token(&v.to_string(), Mode::Draft))
}

/// A link's URL or label, or an element's JSON: in a draft only `\`, `>`, `|` and a backtick
/// (three would open a code block) need a backslash there.
fn escape_token(text: &str, mode: Mode) -> String {
    match mode {
        Mode::Mrkdwn => escape(text, mode),
        Mode::Draft => {
            let mut out = String::with_capacity(text.len());
            for c in text.chars() {
                if matches!(c, '\\' | '>' | '|' | '`') {
                    out.push('\\');
                }
                out.push(c);
            }
            out
        }
    }
}

/// In a draft, a line that would read as a numbered item (`12. `) gets its `.` escaped.
fn guard_number(line: String, mode: Mode) -> String {
    if mode == Mode::Mrkdwn {
        return line;
    }
    let spaces = line.len() - line.trim_start_matches(' ').len();
    let digits = line[spaces..].len()
        - line[spaces..]
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .len();
    let dot = spaces + digits;
    if digits > 0 && line[dot..].starts_with('.') {
        let mut out = line;
        out.insert(dot, '\\');
        return out;
    }
    line
}

/// The markers a style draws, in [`MARKS`] order; underline has none.
fn marks(s: Style) -> [bool; 4] {
    [s.bold, s.italic, s.strike, s.code]
}

/// A mention's or emoji's markers: no code, which would show its token as text.
fn pill_marks(s: Style) -> [bool; 4] {
    marks(Style { code: false, ..s })
}

enum Seg {
    /// Raw text, escaped when written.
    Text(String),
    /// Written as is.
    Atom(String),
}

fn segments(inlines: &[Inline], mode: Mode) -> Vec<(Seg, [bool; 4])> {
    let plain = [false; 4];
    let mut segs: Vec<(Seg, [bool; 4])> = Vec::new();
    for inline in inlines {
        let (seg, m) = match inline {
            Inline::Text { text, style } => (Seg::Text(text.clone()), marks(*style)),
            Inline::Link { url, text, style } => {
                let label = text
                    .as_deref()
                    .filter(|t| t != url)
                    .map(|t| format!("|{}", escape_token(t, mode)))
                    .unwrap_or_default();
                let token = format!("<{}{label}>", escape_token(url, mode));
                (Seg::Atom(token), marks(*style))
            }
            Inline::User(id, style) => (Seg::Atom(format!("<@{id}>")), pill_marks(*style)),
            Inline::Channel(id, style) => (Seg::Atom(format!("<#{id}>")), pill_marks(*style)),
            Inline::Group(id, style) => (Seg::Atom(format!("<!subteam^{id}>")), pill_marks(*style)),
            Inline::Broadcast(b, style) => {
                (Seg::Atom(format!("<!{}>", b.word())), pill_marks(*style))
            }
            Inline::Emoji {
                name,
                skin_tone,
                style,
            } => {
                let tone = skin_tone
                    .map(|t| format!(":skin-tone-{t}:"))
                    .unwrap_or_default();
                (Seg::Atom(format!(":{name}:{tone}")), pill_marks(*style))
            }
            Inline::Other(v) if mode == Mode::Draft => {
                (Seg::Atom(kept_token(DRAFT_ELEMENT, v)), plain)
            }
            Inline::Other(v) => {
                let text = ["fallback", "text"]
                    .iter()
                    .find_map(|k| v.get(*k).and_then(Value::as_str))
                    .unwrap_or_default();
                (Seg::Text(text.to_string()), plain)
            }
        };
        match (segs.last_mut(), seg) {
            (Some((Seg::Text(prev), pm)), Seg::Text(t)) if *pm == m => prev.push_str(&t),
            (_, seg) => segs.push((seg, m)),
        }
    }
    segs
}

/// One line of inlines with markers opened and closed around runs. In mrkdwn a run's
/// leading and trailing whitespace sits outside its markers (Slack reads no marker next to
/// whitespace); a draft keeps every boundary exactly.
fn write_line(inlines: &[Inline], mode: Mode) -> String {
    let mut out = String::new();
    let mut open: Vec<usize> = Vec::new();
    let mut pending = String::new();
    for (seg, m) in segments(inlines, mode) {
        let (lead, core, trail) = match &seg {
            Seg::Text(t) if mode == Mode::Mrkdwn => {
                let core = t.trim();
                if core.is_empty() {
                    pending.push_str(t);
                    continue;
                }
                let lead = &t[..t.len() - t.trim_start().len()];
                let trail = &t[t.trim_end().len()..];
                (lead, escape(core, mode), trail)
            }
            Seg::Text(t) => ("", escape(t, mode), ""),
            Seg::Atom(a) => ("", a.clone(), ""),
        };
        pending.push_str(lead);
        let keep = open.iter().take_while(|&&f| m[f]).count();
        while open.len() > keep {
            out.push(MARKS[open.pop().expect("longer than keep")]);
        }
        out.push_str(&pending);
        pending.clear();
        for f in 0..MARKS.len() {
            if m[f] && !open.contains(&f) {
                out.push(MARKS[f]);
                open.push(f);
            }
        }
        out.push_str(&core);
        pending.push_str(trail);
    }
    while let Some(f) = open.pop() {
        out.push(MARKS[f]);
    }
    out.push_str(&pending);
    out
}
