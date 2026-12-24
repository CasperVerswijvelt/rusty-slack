//! Text files and snippets (D10 to D12): which files are text, the lines a message shows,
//! decoding and splitting for the large view, and what is expanded or open. Fetching lives in
//! `sync/text_files.rs`. In memory only.

use crate::files::{FileClass, file_class};
use crate::view::{FileRow, kind_label};
use slack_store::FileRecord;
use std::sync::Arc;

/// The largest file fetched as text.
pub(crate) const TEXT_MAX: u64 = 1024 * 1024;
/// Lines of Slack's preview kept and shown folded.
const FOLDED_LINES: usize = 5;
/// Lines an expanded file shows in its message.
const EXPANDED_LINES: u32 = 100;
/// Characters of a line in a message.
const LINE_CHARS: usize = 400;
/// Characters of a row of the large view.
const ROW_CHARS: usize = 2000;
/// Expanded files held; expanding another folds the oldest.
const EXPANDED_MAX: usize = 20;

/// The text part of a [`FileRow`]: monospace lines, no wrap.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TextPreview {
    /// Up to 5 lines folded, up to 100 expanded. Empty: Slack gave no preview, and the file
    /// is a card.
    pub lines: Vec<String>,
    /// Lines of the whole file, when known.
    pub total: Option<u32>,
    /// The button under the lines: "Show 7 more lines", "Show more" or, expanded, "Show
    /// less". `None`: no button. It sends [`crate::TextFilesCommand::Expand`], or
    /// [`crate::TextFilesCommand::Fold`] when `expanded`.
    pub more_label: Option<String>,
    pub expanded: bool,
    /// The file is being fetched to expand it.
    pub loading: bool,
    /// Why expanding failed; the button tries again.
    pub error: Option<String>,
    /// "Open to see all 240 lines", under an expanded file that has more than are shown.
    pub footer: Option<String>,
    /// The large view can show it ([`crate::TextFilesCommand::Open`]); else it is only
    /// downloaded.
    pub open: bool,
}

/// One row of a [`TextDoc`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextLine<'a> {
    /// The line of the file, from 1. A long line takes several rows with one number.
    pub number: u32,
    /// The first row of its line: the one that shows the number.
    pub first: bool,
    pub text: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
struct Span {
    start: u32,
    end: u32,
    number: u32,
}

/// A whole text file, split into the rows the large view draws.
#[derive(Debug, PartialEq, Eq)]
pub struct TextDoc {
    text: String,
    rows: Vec<Span>,
}

impl TextDoc {
    /// Decodes (UTF-8, or UTF-16 with a byte order mark, else lossy) and splits. Slow for a
    /// large file: off the UI and sync threads.
    pub(crate) fn read(bytes: Vec<u8>) -> TextDoc {
        let text = decode(bytes);
        let mut rows = Vec::new();
        let mut offset = 0;
        for (i, raw) in text.split_inclusive('\n').enumerate() {
            let line = raw.strip_suffix('\n').unwrap_or(raw);
            let mut rest = line.strip_suffix('\r').unwrap_or(line);
            let mut start = offset;
            loop {
                let len = rest
                    .char_indices()
                    .nth(ROW_CHARS)
                    .map_or(rest.len(), |(at, _)| at);
                rows.push(Span {
                    start: start as u32,
                    end: (start + len) as u32,
                    number: i as u32 + 1,
                });
                rest = &rest[len..];
                start += len;
                if rest.is_empty() {
                    break;
                }
            }
            offset += raw.len();
        }
        TextDoc { text, rows }
    }

    /// How many rows there are; 0 for an empty file.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// How many lines the file has.
    pub fn line_count(&self) -> u32 {
        self.rows.last().map_or(0, |r| r.number)
    }

    /// Row `i`, below [`TextDoc::len`].
    pub fn row(&self, i: usize) -> TextLine<'_> {
        let r = &self.rows[i];
        TextLine {
            number: r.number,
            first: i == 0 || self.rows[i - 1].number != r.number,
            text: &self.text[r.start as usize..r.end as usize],
        }
    }

    /// The text between two points of a selection, each a row and a byte in its text: the
    /// file's own line breaks, none where a long line was split.
    pub fn between(&self, from: (usize, usize), to: (usize, usize)) -> &str {
        let at = |(row, byte): (usize, usize)| {
            let span = self.rows.get(row)?;
            Some((span.start as usize + byte).min(span.end as usize))
        };
        let range = at(from).zip(at(to));
        range
            .and_then(|(a, b)| self.text.get(a..b))
            .unwrap_or_default()
    }

    /// The whole decoded file (Copy all).
    pub fn text(&self) -> &str {
        &self.text
    }

    /// The lines an expanded file shows in its message.
    pub(crate) fn shown_lines(&self) -> Vec<String> {
        (0..self.len())
            .map(|i| self.row(i))
            .take_while(|r| r.number <= EXPANDED_LINES)
            .filter(|r| r.first)
            .map(|r| cut(r.text).to_string())
            .collect()
    }
}

fn decode(mut bytes: Vec<u8>) -> String {
    let utf16 = |bytes: &[u8], word: fn([u8; 2]) -> u16| {
        let pairs = bytes[2..].chunks(2);
        let words = pairs.map(|p| p.try_into().map_or(0xfffd, word));
        char::decode_utf16(words)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    };
    match bytes.get(..2) {
        Some([0xff, 0xfe]) => return utf16(&bytes, u16::from_le_bytes),
        Some([0xfe, 0xff]) => return utf16(&bytes, u16::from_be_bytes),
        _ => {}
    }
    if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        bytes.drain(..3);
    }
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

fn cut(line: &str) -> &str {
    line.char_indices()
        .nth(LINE_CHARS)
        .map_or(line, |(at, _)| &line[..at])
}

/// Slack's `preview` as the cache keeps it: 5 lines of 400 characters.
pub(crate) fn cut_preview(preview: &str) -> String {
    let lines: Vec<&str> = preview.lines().take(FOLDED_LINES).map(cut).collect();
    lines.join("\n")
}

/// Whether the file is shown as text (D10). One kept outside Slack and a post are not: they
/// open in the browser, and are never fetched.
fn is_text(f: &FileRecord) -> bool {
    let mode = f.mode.as_deref().unwrap_or("");
    if f.is_external || matches!(mode, "external" | "post" | "space" | "docs") {
        return false;
    }
    if crate::clip::clip_kind(f).is_some() {
        return false;
    }
    mode == "snippet"
        || f.mimetype
            .as_deref()
            .is_some_and(|m| m.starts_with("text/"))
        || file_class(f.filetype.as_deref(), f.mimetype.as_deref()) == FileClass::Code
}

/// Whether the file is a web page by type: only then may the answer to its fetch be one.
pub(crate) fn is_html_file(f: &FileRecord) -> bool {
    slack_api::is_html(f.mimetype.as_deref()) || kind_label(f.filetype.as_deref(), None) == "HTML"
}

/// The folded text part of `f`; `None` when it is not shown as text.
pub(crate) fn preview(f: &FileRecord) -> Option<TextPreview> {
    if !is_text(f) {
        return None;
    }
    let lines: Vec<String> = f
        .preview
        .as_deref()
        .map(|p| {
            p.lines()
                .take(FOLDED_LINES)
                .map(|l| cut(l).into())
                .collect()
        })
        .unwrap_or_default();
    let open = f.size.is_none_or(|s| s <= TEXT_MAX);
    let shown = lines.len() as u32;
    let more =
        shown > 0 && open && (f.preview_is_truncated || f.lines.is_none_or(|total| total > shown));
    let more_label = more.then(|| match f.lines.and_then(|t| t.checked_sub(shown)) {
        Some(1) => "Show 1 more line".to_string(),
        Some(n) if n > 1 => format!("Show {n} more lines"),
        _ => "Show more".to_string(),
    });
    Some(TextPreview {
        lines,
        total: f.lines,
        more_label,
        open,
        ..TextPreview::default()
    })
}

/// Puts what is expanded into the rows of one message. `None`: nothing expands there.
pub(crate) fn apply(files: &mut [FileRow], texts: Option<&TextFiles>) {
    for file in files {
        let Some(text) = &mut file.text else { continue };
        let Some(texts) = texts else {
            text.more_label = None;
            continue;
        };
        match texts.expanded.iter().find(|e| e.file_id == file.id) {
            None => {}
            Some(Expanded {
                state: Lines::Loading,
                ..
            }) => text.loading = true,
            Some(Expanded {
                state: Lines::Failed(why),
                ..
            }) => text.error = Some(why.clone()),
            Some(Expanded {
                state: Lines::Ready { lines, total },
                ..
            }) => {
                text.lines = lines.clone();
                text.total = Some(*total);
                text.expanded = true;
                text.more_label = Some("Show less".into());
                text.footer =
                    (*total > EXPANDED_LINES).then(|| format!("Open to see all {total} lines"));
            }
        }
    }
}

/// The file of the large view.
#[derive(Debug, Clone, PartialEq)]
pub struct TextView {
    pub file_id: String,
    pub name: String,
    pub load: TextLoad,
    /// The file was deleted while open: what is shown stays, nothing more can be asked of it.
    pub deleted: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum TextLoad {
    Loading,
    Ready(Arc<TextDoc>),
    Failed(String),
}

#[derive(Debug)]
pub(crate) enum Lines {
    Loading,
    Ready { lines: Vec<String>, total: u32 },
    Failed(String),
}

#[derive(Debug)]
struct Expanded {
    file_id: String,
    /// The fetch whose answer it takes.
    seq: u64,
    state: Lines,
}

/// The expanded files of one workspace, oldest first, and the one in the large view.
#[derive(Debug, Default)]
pub struct TextFiles {
    expanded: Vec<Expanded>,
    view: Option<(u64, TextView)>,
    seq: u64,
}

impl TextFiles {
    /// Starts expanding `id`: the fetch's number, and the file folded to make room. `None`
    /// while it is expanded or on its way.
    pub(crate) fn expand(&mut self, id: &str) -> Option<(u64, Option<String>)> {
        if let Some(i) = self.expanded.iter().position(|e| e.file_id == id) {
            if !matches!(self.expanded[i].state, Lines::Failed(_)) {
                return None;
            }
            self.expanded.remove(i);
        }
        let evicted =
            (self.expanded.len() >= EXPANDED_MAX).then(|| self.expanded.remove(0).file_id);
        self.seq += 1;
        self.expanded.push(Expanded {
            file_id: id.into(),
            seq: self.seq,
            state: Lines::Loading,
        });
        Some((self.seq, evicted))
    }

    /// False when it was folded since, and the answer is dropped.
    pub(crate) fn expanded_as(&mut self, seq: u64, state: Lines) -> bool {
        let entry = self.expanded.iter_mut().find(|e| e.seq == seq);
        entry.map(|e| e.state = state).is_some()
    }

    pub(crate) fn fold(&mut self, id: &str) -> bool {
        let before = self.expanded.len();
        self.expanded.retain(|e| e.file_id != id);
        self.expanded.len() != before
    }

    /// Shows `id` in the large view; the number of its fetch.
    pub(crate) fn open(&mut self, file_id: String, name: String) -> u64 {
        self.seq += 1;
        let view = TextView {
            file_id,
            name,
            load: TextLoad::Loading,
            deleted: false,
        };
        self.view = Some((self.seq, view));
        self.seq
    }

    /// False when the view was closed or shows another since, and the answer is dropped.
    pub(crate) fn loaded(&mut self, seq: u64, load: TextLoad) -> bool {
        let view = self.view.as_mut().filter(|v| v.0 == seq);
        view.map(|v| v.1.load = load).is_some()
    }

    /// File `id` was deleted: whether it is the one shown.
    pub(crate) fn gone(&mut self, id: &str) -> bool {
        let view = self.view.as_mut().filter(|v| v.1.file_id == id);
        view.map(|v| v.1.deleted = true).is_some()
    }

    pub(crate) fn close(&mut self) -> bool {
        self.view.take().is_some()
    }

    pub(crate) fn view(&self) -> Option<TextView> {
        self.view.as_ref().map(|v| v.1.clone())
    }
}

#[cfg(test)]
mod tests;
