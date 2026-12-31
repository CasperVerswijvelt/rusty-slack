//! Standard Markdown, as a received `markdown` block has it, to the pieces a message row draws.
//! Block level here, a line's own markup in `inline.rs`. What is not understood stays as text.
//! Time is linear in the text and nothing recurses but one level of quote.

mod inline;
mod plain;
#[cfg(test)]
mod tests;

use crate::mrkdwn::{NameLookup, Span, TextStyle};
use crate::rows::content::{BlockRow, said};
use crate::rows::table::view_of;
use slack_store::{TableAlignRecord, TableColumnRecord};
use std::sync::Arc;

pub(crate) use plain::mrkdwn;

/// Lists nest no deeper than this.
const MAX_LEVEL: usize = 6;
/// Slack's limits for a `table` block: past them the lines stay text.
const MAX_COLUMNS: usize = 20;
const MAX_ROWS: usize = 201;

#[cfg(test)]
thread_local!(static STEPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) });

/// Counts what a look ahead reads, so that a test can bound it.
fn step(_read: usize) {
    #[cfg(test)]
    STEPS.with(|s| s.set(s.get() + _read));
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Piece {
    /// Running text: paragraphs, lists, quotes and code.
    Said(Vec<Span>),
    Header(Vec<Span>),
    Divider,
    Table {
        rows: Vec<Vec<Vec<Span>>>,
        aligns: Vec<TableAlignRecord>,
    },
}

/// The rows of a `markdown` block.
pub(crate) fn rows(text: &str, names: &impl NameLookup) -> Vec<BlockRow> {
    let row = |piece| match piece {
        Piece::Said(spans) => said(spans),
        Piece::Header(spans) => BlockRow::Header(spans),
        Piece::Divider => BlockRow::Divider,
        Piece::Table { rows, aligns } => {
            let columns: Vec<_> = (aligns.into_iter())
                .map(|align| TableColumnRecord {
                    align,
                    wrapped: true,
                })
                .collect();
            BlockRow::Table(Arc::new(view_of(rows, &columns, None, None)))
        }
    };
    parse(text, names).into_iter().map(row).collect()
}

/// Whether a `markdown` block draws a table.
pub(crate) fn has_table(text: &str) -> bool {
    let pieces = parse(text, &plain::NoNames);
    pieces.iter().any(|p| matches!(p, Piece::Table { .. }))
}

pub(crate) fn parse(text: &str, names: &impl NameLookup) -> Vec<Piece> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Out::default();
    blocks(&lines, false, names, &mut out);
    out.flush();
    out.pieces
}

/// What the last thing added to the running text was.
#[derive(Default, Clone, Copy, PartialEq)]
enum Last {
    /// Nothing, or a quote's start: no line break before what follows.
    #[default]
    Edge,
    Line,
    Item,
    Quote,
}

#[derive(Default)]
struct Out {
    pieces: Vec<Piece>,
    said: Vec<Span>,
    last: Last,
    /// A blank line since the last thing added.
    blank: bool,
}

impl Out {
    fn flush(&mut self) {
        if !self.said.is_empty() {
            let said = std::mem::take(&mut self.said);
            self.pieces.push(Piece::Said(said));
        }
        self.last = Last::Edge;
        self.blank = false;
    }

    fn piece(&mut self, piece: Piece) {
        self.flush();
        self.pieces.push(piece);
    }

    fn push(&mut self, span: Span) {
        match (self.said.last_mut(), span) {
            (
                Some(Span::Text { text, style }),
                Span::Text {
                    text: more,
                    style: same,
                },
            ) if *style == same => text.push_str(&more),
            (_, span) => self.said.push(span),
        }
    }

    fn breaks(&mut self, n: usize) {
        if n > 0 {
            self.push(Span::Text {
                text: "\n".repeat(n),
                style: TextStyle::default(),
            });
        }
    }

    /// The break before a line of its own. A quote is a box: no break is needed after one.
    fn line(&mut self, kind: Last) {
        let blank = std::mem::take(&mut self.blank);
        let n = match self.last {
            Last::Edge => 0,
            Last::Quote => usize::from(blank),
            // Items apart by a blank line are still one list.
            Last::Item if kind == Last::Item => 1,
            Last::Line | Last::Item => 1 + usize::from(blank),
        };
        self.breaks(n);
        self.last = kind;
    }

    fn spans(&mut self, spans: Vec<Span>) {
        spans.into_iter().for_each(|s| self.push(s));
    }
}

/// Leading white space, a tab as four.
fn indent(line: &str) -> usize {
    line.chars()
        .take_while(|c| matches!(c, ' ' | '\t'))
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum()
}

/// A fence line: its character, how many, and what follows them.
fn fence(line: &str) -> Option<(char, usize, &str)> {
    let line = line.trim();
    let mark = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let count = line.chars().take_while(|c| *c == mark).count();
    let rest = &line[count..];
    // Backticks after the fence make it code within a line.
    (count >= 3 && !(mark == '`' && rest.contains('`'))).then_some((mark, count, rest))
}

/// For each line, the longest closing fence of backticks and of tildes at or after it, so that
/// an unclosed fence costs no scan.
fn closers(lines: &[&str]) -> Vec<[usize; 2]> {
    let mut out = vec![[0; 2]; lines.len() + 1];
    for i in (0..lines.len()).rev() {
        out[i] = out[i + 1];
        if let Some((mark, count, "")) = fence(lines[i]) {
            let k = usize::from(mark == '~');
            out[i][k] = out[i][k].max(count);
        }
    }
    out
}

fn is_rule(line: &str) -> bool {
    let line = line.trim();
    let Some(mark) = line.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else {
        return false;
    };
    line.chars().all(|c| c == mark || c == ' ') && line.chars().filter(|c| *c == mark).count() >= 3
}

/// A quote line without its markers. Quotes do not nest: every marker goes.
fn unquoted(line: &str) -> Option<&str> {
    let mut rest = line.trim_start().strip_prefix('>')?;
    loop {
        rest = rest.strip_prefix(' ').unwrap_or(rest);
        match rest.strip_prefix('>') {
            Some(more) => rest = more,
            None => return Some(rest),
        }
    }
}

/// The words of a `#` header line.
fn header(line: &str) -> Option<&str> {
    let line = line.trim();
    let level = line.chars().take_while(|c| *c == '#').count();
    let rest = line[level..].strip_prefix([' ', '\t'])?;
    if !(1..=6).contains(&level) {
        return None;
    }
    // A closing run of `#` after a space is not part of it.
    let open = rest.trim_end_matches('#');
    let words = match open.ends_with(' ') {
        true => open,
        false => rest,
    };
    Some(words.trim()).filter(|w| !w.is_empty())
}

struct Item<'a> {
    /// The number of an ordered one.
    number: Option<u64>,
    text: &'a str,
}

fn item(line: &str) -> Option<Item<'_>> {
    let line = line.trim_start();
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let (number, rest) = match digits {
        0 => (None, line.strip_prefix(['-', '*', '+'])?),
        1..=9 => (
            line[..digits].parse().ok(),
            line[digits..].strip_prefix(['.', ')'])?,
        ),
        _ => return None,
    };
    let text = rest.strip_prefix([' ', '\t'])?.trim();
    (!text.is_empty()).then_some(Item { number, text })
}

/// A table row's cells. `\|` is a bar in a cell.
fn cells(line: &str) -> Vec<String> {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let mut out = vec![String::new()];
    let mut chars = line.chars().peekable();
    let mut ended = false;
    while let Some(c) = chars.next() {
        ended = false;
        let cell = out.last_mut().expect("never empty");
        match c {
            '\\' if chars.peek() == Some(&'|') => cell.extend(chars.next()),
            '\\' => {
                cell.push(c);
                cell.extend(chars.next());
            }
            '|' => {
                out.push(String::new());
                ended = true;
            }
            _ => cell.push(c),
        }
    }
    if ended {
        out.pop();
    }
    out.iter_mut().for_each(|c| *c = c.trim().to_string());
    out
}

/// The alignments of a table's second line, `|:--|--:|`.
fn delimiter(line: &str) -> Option<Vec<TableAlignRecord>> {
    if !line.contains('|') {
        return None;
    }
    let align = |cell: String| {
        let (left, right) = (cell.starts_with(':'), cell.ends_with(':'));
        let dashes = cell.trim_start_matches(':').trim_end_matches(':');
        (!dashes.is_empty() && dashes.chars().all(|c| c == '-')).then_some(match (left, right) {
            (true, true) => TableAlignRecord::Center,
            (false, true) => TableAlignRecord::Right,
            _ => TableAlignRecord::Left,
        })
    };
    cells(line).into_iter().map(align).collect()
}

/// The alignments of the table that starts at `lines[0]`.
fn table_start(lines: &[&str]) -> Option<Vec<TableAlignRecord>> {
    let (head, under) = (lines.first()?, lines.get(1)?);
    if !head.contains('|') {
        return None;
    }
    let aligns = delimiter(under)?;
    (aligns.len() <= MAX_COLUMNS && cells(head).len() == aligns.len()).then_some(aligns)
}

/// Whether a block other than a paragraph starts at `lines[0]`.
fn starts_block(lines: &[&str], quoted: bool, closed: [usize; 2]) -> bool {
    let line = lines[0];
    let fenced =
        fence(line).is_some_and(|(mark, count, _)| closed[usize::from(mark == '~')] >= count);
    fenced
        || header(line).is_some()
        || (!quoted
            && (is_rule(line) || line.trim_start().starts_with('>') || table_start(lines).is_some()))
        // A number other than 1 does not end a paragraph: it may be a year.
        || item(line).is_some_and(|i| i.number.is_none_or(|n| n == 1))
}

/// An open list level: where its markers are, and the next number of an ordered one.
struct Level {
    indent: usize,
    next: Option<u64>,
}

/// `text` without a hard break at its end, for a line that another follows.
fn unbroken(text: &str) -> &str {
    let text = text.trim_end();
    text.strip_suffix('\\').unwrap_or(text)
}

fn blocks(lines: &[&str], quoted: bool, names: &impl NameLookup, out: &mut Out) {
    let closers = closers(lines);
    let mut list: Vec<Level> = Vec::new();
    let inline = |text: &str| inline::parse(text, names);
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            out.blank = true;
            i += 1;
            continue;
        }
        let depth = indent(line);
        if let Some((mark, count, _)) = fence(line) {
            let k = usize::from(mark == '~');
            if closers[i + 1][k] >= count {
                let closes =
                    |l: &str| matches!(fence(l), Some((m, n, "")) if m == mark && n >= count);
                let body = lines[i + 1..].iter().take_while(|l| !closes(l));
                let body: Vec<&str> = body
                    .map(|l| {
                        let cut = l.len() - l.trim_start_matches(' ').len();
                        &l[cut.min(depth)..]
                    })
                    .collect();
                if !body.iter().all(|l| l.trim().is_empty()) {
                    if depth == 0 {
                        list.clear();
                    }
                    // As mrkdwn's spans: a break on each side of the box, none at a quote's edge.
                    if matches!(out.last, Last::Line | Last::Item) {
                        out.breaks(1);
                    }
                    out.push(Span::CodeBlock(body.join("\n")));
                    out.last = Last::Line;
                    out.blank = false;
                    i += body.len() + 2;
                    continue;
                }
            }
        }
        if !quoted && line.trim_start().starts_with('>') {
            let inner: Vec<&str> = lines[i..].iter().map_while(|l| unquoted(l)).collect();
            step(inner.len());
            if inner.iter().any(|l| !l.trim().is_empty()) {
                list.clear();
                if out.blank && out.last != Last::Edge {
                    out.breaks(1);
                }
                out.push(Span::QuoteStart);
                (out.last, out.blank) = (Last::Edge, false);
                blocks(&inner, true, names, out);
                out.push(Span::QuoteEnd);
                (out.last, out.blank) = (Last::Quote, false);
                i += inner.len();
                continue;
            }
            // Markers alone stay as text, the whole run at once: a line at a time would
            // collect the rest of it again for each.
            let run: Vec<&str> = lines[i..i + inner.len()].iter().map(|l| l.trim()).collect();
            list.clear();
            out.line(Last::Line);
            out.spans(inline(&run.join("\n")));
            i += run.len();
            continue;
        }
        if let Some(words) = header(line) {
            list.clear();
            let mut spans = inline(words);
            if quoted {
                spans.iter_mut().for_each(bold);
                out.line(Last::Line);
                out.spans(spans);
            } else {
                out.piece(Piece::Header(spans));
            }
            i += 1;
            continue;
        }
        if !quoted && is_rule(line) {
            list.clear();
            out.piece(Piece::Divider);
            i += 1;
            continue;
        }
        if !quoted && let Some(aligns) = table_start(&lines[i..]) {
            list.clear();
            let columns = aligns.len();
            let body = (lines[i + 2..].iter())
                .take_while(|l| l.contains('|'))
                .take(MAX_ROWS - 1);
            let rows: Vec<_> = std::iter::once(&line)
                .chain(body)
                .map(|l| {
                    let mut cells = cells(l);
                    cells.resize(columns, String::new());
                    cells.iter().map(|c| inline(c)).collect::<Vec<_>>()
                })
                .collect();
            i += rows.len() + 1;
            out.piece(Piece::Table { rows, aligns });
            continue;
        }
        let found = item(line).filter(|x| {
            let interrupts = !list.is_empty() || out.blank || out.last != Last::Line;
            interrupts || x.number.is_none_or(|n| n == 1)
        });
        let (marker, first, level) = match found {
            Some(x) => {
                while list.last().is_some_and(|l| l.indent > depth) {
                    list.pop();
                }
                let nests = list.last().is_none_or(|l| depth >= l.indent + 2);
                if nests && list.len() < MAX_LEVEL {
                    list.push(Level {
                        indent: depth,
                        next: x.number,
                    });
                }
                let level = list.len() - 1;
                let top = &mut list[level];
                if top.next.is_some() != x.number.is_some() {
                    top.next = x.number;
                }
                let mut marker = match top.next {
                    Some(n) => format!("{n}. "),
                    None => "• ".into(),
                };
                top.next = top.next.map(|n| n + 1);
                let (done, open) = (x.text.strip_prefix("[x] "), x.text.strip_prefix("[ ] "));
                let done = done.or_else(|| x.text.strip_prefix("[X] "));
                let text = match (done, open) {
                    (None, None) => x.text,
                    (ticked, unticked) => {
                        let bullet = if marker == "• " { "" } else { &marker };
                        let tick = if ticked.is_some() { "☑" } else { "☐" };
                        marker = format!("{bullet}{tick} ");
                        ticked.or(unticked).unwrap_or_default()
                    }
                };
                (marker, text, Some(level))
            }
            // A further paragraph of an item.
            None if depth > 0 && !list.is_empty() => (String::new(), line, Some(list.len() - 1)),
            None => {
                list.clear();
                (String::new(), line, None)
            }
        };
        // Every line that carries on the paragraph or item.
        let more = |from: usize, listed: bool| {
            let carries = |j: &usize| {
                let rest = &lines[*j..];
                !rest[0].trim().is_empty()
                    && item(rest[0]).is_none_or(|x| !listed && x.number.is_some_and(|n| n != 1))
                    && !starts_block(rest, quoted, closers[*j + 1])
            };
            (from..lines.len()).take_while(carries).count()
        };
        let rest = more(i + 1, level.is_some());
        let pad = level.map_or(String::new(), |l| "    ".repeat(l));
        let under = match level {
            Some(_) => format!("\n{pad}  "),
            None => "\n".into(),
        };
        let mut text = String::new();
        let further = lines[i + 1..i + 1 + rest].iter();
        for (n, l) in std::iter::once(&first).chain(further).enumerate() {
            if n > 0 {
                text.push_str(&under);
            }
            let l = l.trim_start();
            text.push_str(if n < rest { unbroken(l) } else { l.trim_end() });
        }
        out.line(if level.is_some() {
            Last::Item
        } else {
            Last::Line
        });
        let lead = match marker.is_empty() && level.is_some() {
            true => format!("{pad}  "),
            false => format!("{pad}{marker}"),
        };
        if !lead.is_empty() {
            out.push(Span::Text {
                text: lead,
                style: TextStyle::default(),
            });
        }
        out.spans(inline(&text));
        i += 1 + rest;
    }
}

fn bold(span: &mut Span) {
    if let Span::Text { style, .. }
    | Span::Link { style, .. }
    | Span::UserMention { style, .. }
    | Span::ChannelMention { style, .. }
    | Span::GroupMention { style, .. }
    | Span::Broadcast { style, .. } = span
    {
        style.bold = true;
    }
}
