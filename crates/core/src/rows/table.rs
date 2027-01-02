//! A table block as drawn: cells as spans, a width per column, how many rows show and what a
//! screen reader says.

use crate::mrkdwn::{NameLookup, Span, one_line, parse_literal, parse_mrkdwn};
use crate::rows::content::rich_spans;
use slack_store::{TableAlignRecord, TableCellRecord, TableColumnRecord, TableRecord};

/// Data rows a table shows before any press of "Show more".
const FIRST_ROWS: usize = 10;
/// Data rows one more press adds.
const MORE_ROWS: usize = 50;

/// Column widths in pt, at the body font.
const MIN_W: f32 = 60.0;
const MAX_W: f32 = 280.0;
/// The space left and right of a cell's text, together, with a little to spare.
const PAD_W: f32 = 18.0;
const FONT: f32 = 15.0;
const BOLD: f32 = 1.07;
/// The colour square after a hex value, and the gap before it.
const SWATCH_W: f32 = 15.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TableAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TableColumnView {
    pub align: TableAlign,
    pub wrapped: bool,
    /// In pt, estimated from the longest text.
    pub width: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TableLine {
    /// One per column. A cell of a column that does not wrap is one line.
    pub cells: Vec<Vec<Span>>,
    /// "Header: value, ..." for screen readers.
    pub sentence: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TableView {
    pub caption: Option<String>,
    pub columns: Vec<TableColumnView>,
    /// The first is the header.
    pub rows: Vec<TableLine>,
    /// "Table, 5 rows, 3 columns", after the caption when there is one. Rows without the header.
    pub label: String,
    /// The column whose cells name their row.
    pub row_header: Option<usize>,
}

impl TableView {
    pub fn data_rows(&self) -> usize {
        self.rows.len().saturating_sub(1)
    }

    /// The columns' widths together, in pt.
    pub fn width(&self) -> f32 {
        self.columns.iter().map(|c| c.width).sum()
    }
}

/// Which rows show after `presses` of "Show more".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableFold {
    /// Data rows shown, the header not counted.
    pub shown: usize,
    /// "Show 50 more rows"; `None` when all show.
    pub more: Option<String>,
    /// Whether "Show fewer rows" is there.
    pub fewer: bool,
}

pub fn table_fold(data_rows: usize, presses: usize) -> TableFold {
    let shown = data_rows.min(FIRST_ROWS.saturating_add(presses.saturating_mul(MORE_ROWS)));
    let next = (data_rows - shown).min(MORE_ROWS);
    TableFold {
        shown,
        more: (next > 0).then(|| format!("Show {} more {}", next, plural(next, "row"))),
        fewer: shown > FIRST_ROWS,
    }
}

fn plural(n: usize, word: &str) -> String {
    let s = if n == 1 { "" } else { "s" };
    format!("{word}{s}")
}

pub(crate) fn table_view(t: &TableRecord, names: &impl NameLookup) -> TableView {
    let cells = |row: &Vec<TableCellRecord>| row.iter().map(|c| spans(c, names)).collect();
    let rows = t.rows.iter().map(cells).collect();
    view_of(rows, &t.columns, t.caption.clone(), t.row_header)
}

/// A table of cells already read.
pub(crate) fn view_of(
    cells_of: Vec<Vec<Vec<Span>>>,
    settings: &[TableColumnRecord],
    caption: Option<String>,
    row_header: Option<usize>,
) -> TableView {
    let count = cells_of.iter().map(Vec::len).max().unwrap_or(0);
    let mut columns: Vec<TableColumnView> = (0..count)
        .map(|i| {
            let c = settings.get(i).copied().unwrap_or_default();
            TableColumnView {
                align: match c.align {
                    TableAlignRecord::Left => TableAlign::Left,
                    TableAlignRecord::Center => TableAlign::Center,
                    TableAlignRecord::Right => TableAlign::Right,
                },
                wrapped: c.wrapped,
                width: MIN_W,
            }
        })
        .collect();
    let mut head: Vec<String> = Vec::new();
    let rows: Vec<TableLine> = (cells_of.into_iter().enumerate())
        .map(|(n, row)| {
            let mut said = Vec::new();
            let cells = (columns.iter_mut().enumerate())
                .map(|(i, column)| {
                    let spans = row.get(i).cloned().unwrap_or_default();
                    let plain = crate::spans_text(&spans);
                    let spans = if column.wrapped {
                        spans
                    } else {
                        one_line(&spans)
                    };
                    let bold = if n == 0 { BOLD } else { 1.0 };
                    let wide = (longest_line(&spans) * bold + PAD_W).ceil().min(MAX_W);
                    column.width = column.width.max(wide);
                    let value = plain.split_whitespace().collect::<Vec<_>>().join(" ");
                    if n == 0 {
                        head.push(value);
                    } else {
                        let value = if value.is_empty() { "blank" } else { &value };
                        match head.get(i).filter(|h| !h.is_empty()) {
                            Some(h) => said.push(format!("{h}: {value}")),
                            None => said.push(value.to_string()),
                        }
                    }
                    spans
                })
                .collect();
            let sentence = match n {
                0 => format!("Header: {}", head.join(", ")),
                _ => said.join(", "),
            };
            TableLine { cells, sentence }
        })
        .collect();
    let data = rows.len().saturating_sub(1);
    let size = format!(
        "{data} {}, {count} {}",
        plural(data, "row"),
        plural(count, "column")
    );
    let label = match &caption {
        Some(caption) => format!("{caption}, table, {size}"),
        None => format!("Table, {size}"),
    };
    TableView {
        caption,
        columns,
        rows,
        label,
        row_header: row_header.filter(|i| *i < count),
    }
}

fn spans(cell: &TableCellRecord, names: &impl NameLookup) -> Vec<Span> {
    match cell {
        TableCellRecord::Text(t) => parse_literal(t),
        TableCellRecord::Mrkdwn(t) => parse_mrkdwn(t, names),
        TableCellRecord::Rich(v) => rich_spans(v, names),
    }
}

/// The widest line `spans` draw.
fn longest_line(spans: &[Span]) -> f32 {
    let (mut longest, mut width) = (0.0_f32, 0.0_f32);
    let mut end = |width: &mut f32| longest = longest.max(std::mem::take(width));
    for span in spans {
        match span {
            Span::QuoteStart | Span::QuoteEnd => end(&mut width),
            Span::Text { text, .. } | Span::Link { text, .. } | Span::CodeBlock(text) => {
                let block = matches!(span, Span::CodeBlock(_));
                if block {
                    end(&mut width);
                }
                // Counted also with the setting off: rather over than under.
                let swatched = matches!(span, Span::Text { style, .. } if !style.code);
                for (i, line) in text.split('\n').enumerate() {
                    if i > 0 {
                        end(&mut width);
                    }
                    width += text_width(line);
                    if swatched {
                        let found = crate::hex_colors(line, (None, None));
                        width += SWATCH_W * found.len() as f32;
                    }
                }
                if block {
                    end(&mut width);
                }
            }
            other => width += text_width(&crate::spans_text(std::slice::from_ref(other))),
        }
    }
    end(&mut width);
    longest
}

/// An estimate of `line` at the body font, rather over than under: layout has no text measure.
fn text_width(line: &str) -> f32 {
    let em = |c: char| match c {
        'i' | 'j' | 'l' | '.' | ',' | ':' | ';' | '\'' | '!' | '|' => 0.3,
        ' ' | 'f' | 'r' | 't' | '(' | ')' | '[' | ']' | '-' | '/' => 0.4,
        'm' | 'w' | 'M' | 'W' | '@' | '%' => 0.9,
        'A'..='Z' => 0.7,
        '0'..='9' => 0.64,
        c if c >= '\u{2E80}' => 1.2,
        _ => 0.57,
    };
    line.chars().map(em).sum::<f32>() * FONT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hex_value_leaves_room_for_its_swatch() {
        let width = |code| {
            let style = crate::TextStyle {
                code,
                ..Default::default()
            };
            let text = "#1264A3".to_string();
            let cell = vec![Span::Text { text, style }];
            // A row under an empty header, which is not bold.
            view_of(vec![vec![vec![]], vec![cell]], &[], None, None).columns[0].width
        };
        // A value in code has no swatch.
        assert_eq!(width(false) - width(true), SWATCH_W);
    }
}
