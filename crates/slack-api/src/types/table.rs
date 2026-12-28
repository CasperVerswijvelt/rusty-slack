//! `table` and `data_table` blocks. A cell this client does not know shows its words, and a
//! table of another shape is a section of them, as any unknown block.

use serde_json::Value;

use super::rich_text::RichTextBlock;
use super::value::{list_of, num_at, raw_str_at, str_at};
use super::words::words;
use crate::decode::Read;

/// Slack's limits: a `data_table` has a header and 200 rows.
const MAX_ROWS: usize = 100;
const MAX_DATA_ROWS: usize = 201;
const MAX_COLUMNS: usize = 20;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum TableAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// One entry of `column_settings`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TableColumn {
    pub align: TableAlign,
    pub wrapped: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableCell {
    /// `raw_text` or `raw_number`, or the label of an `action_cell`: taken literally.
    Text(String),
    /// The words of a cell of an unknown kind.
    Mrkdwn(String),
    Rich(RichTextBlock),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    /// The whole table as mrkdwn, a line per row: what search, previews and copy read.
    pub words: String,
    pub caption: Option<String>,
    /// As sent: there may be fewer or more than the rows have cells.
    pub columns: Vec<TableColumn>,
    /// The first is the header. A row can be shorter than it.
    pub rows: Vec<Vec<TableCell>>,
    /// The column whose cells name their row, on a `data_table`.
    pub row_header: Option<usize>,
}

/// `None` when `v` is not rows of cells.
pub(super) fn table(v: &Value) -> Option<Table> {
    let data = v.get("type").and_then(Value::as_str) == Some("data_table");
    let max = if data { MAX_DATA_ROWS } else { MAX_ROWS };
    let rows: Vec<Vec<TableCell>> = (list_of(v.get("rows")?)?.into_iter())
        .take(max)
        .map(|row| {
            Some(
                list_of(row)?
                    .into_iter()
                    .take(MAX_COLUMNS)
                    .map(cell)
                    .collect(),
            )
        })
        .collect::<Option<_>>()?;
    if rows.is_empty() {
        return None;
    }
    let settings = v.get("column_settings").and_then(list_of);
    let columns = (settings.into_iter().flatten())
        .take(MAX_COLUMNS)
        .map(column)
        .collect();
    let caption = str_at(v, "caption").filter(|_| data);
    let row_header = data.then(|| num_at(v, "row_header_column_index").unwrap_or(0) as usize);
    Some(Table {
        words: words(v).map(|t| t.text).unwrap_or_default(),
        caption,
        columns,
        rows,
        row_header,
    })
}

fn column(v: &Value) -> TableColumn {
    let align = match v.get("align").and_then(Value::as_str) {
        Some("center") => TableAlign::Center,
        Some("right") => TableAlign::Right,
        _ => TableAlign::Left,
    };
    let wrapped = v.get("is_wrapped").and_then(Value::as_bool) == Some(true);
    TableColumn { align, wrapped }
}

fn cell(v: &Value) -> TableCell {
    let other = || TableCell::Mrkdwn(words(v).map(|t| t.text).unwrap_or_default());
    match v.get("type").and_then(Value::as_str) {
        Some("raw_text") => TableCell::Text(raw_str_at(v, "text").unwrap_or_default()),
        Some("raw_number") => {
            let value = || {
                v.get("value")
                    .filter(|n| n.is_number())
                    .map(Value::to_string)
            };
            TableCell::Text(str_at(v, "text").or_else(value).unwrap_or_default())
        }
        Some("rich_text") => RichTextBlock::read(v).map_or_else(other, TableCell::Rich),
        Some("action_cell") => action(v),
        None if v.is_null() => TableCell::Text(String::new()),
        _ => other(),
    }
}

/// An `action_cell` as text: its `fallback`, else what its button says.
fn action(v: &Value) -> TableCell {
    match v.get("fallback").filter(|f| f.is_object()) {
        Some(fallback) => cell(fallback),
        None => {
            let label = v.get("element").and_then(|e| e.get("text"));
            TableCell::Text(label.and_then(|t| str_at(t, "text")).unwrap_or_default())
        }
    }
}
