use super::{record, row, text};
use crate::{BlockRow, TableAlign, TableView, table_fold};
use serde_json::{Value, json};

fn raw(t: &str) -> Value {
    json!({"type": "raw_text", "text": t})
}

fn view(blocks: Value) -> TableView {
    let r = row(json!({"text": "fallback", "blocks": [blocks]}));
    match r.blocks.as_slice() {
        [BlockRow::Table(t)] => (**t).clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_table_is_cells_columns_and_sentences() {
    let long = "a long description that goes on and on ".repeat(4);
    let long = long.trim_end();
    let t = view(json!({"type": "table",
    "column_settings": [{}, {"align": "right"}, {"is_wrapped": true}],
    "rows": [
        [raw("Name"), raw("Cost"), raw("Notes")],
        [{"type": "rich_text", "elements": [{"type": "rich_text_section", "elements": [
            {"type": "user", "user_id": "U1"}]}]}, raw("*3*"), raw(long)],
        [raw("two\nlines")],
    ]}));
    let cells: Vec<Vec<String>> = (t.rows.iter())
        .map(|r| r.cells.iter().map(|c| text(c)).collect())
        .collect();
    assert_eq!(cells[0], ["Name", "Cost", "Notes"]);
    assert_eq!(cells[1], ["@ana", "*3*", long]);
    assert_eq!(cells[2], ["two lines", "", ""]);
    let widths: Vec<f32> = t.columns.iter().map(|c| c.width).collect();
    assert_eq!(widths[1], 60.0);
    assert_eq!(widths[2], 280.0);
    assert!(widths[0] > 60.0 && widths[0] < 110.0, "{widths:?}");
    assert_eq!(t.width(), widths.iter().sum::<f32>());
    assert_eq!(t.columns[1].align, TableAlign::Right);
    assert!(t.columns[2].wrapped && !t.columns[0].wrapped);
    assert_eq!(t.label, "Table, 2 rows, 3 columns");
    assert_eq!(t.rows[0].sentence, "Header: Name, Cost, Notes");
    assert_eq!(
        t.rows[2].sentence,
        "Name: two lines, Cost: blank, Notes: blank"
    );
}

#[test]
fn a_tables_words_stay_the_messages_text() {
    let table = json!({"type": "table", "rows": [[raw("a <b>"), raw("c")], [raw("d")]]});
    let m = record(json!({"text": "", "blocks": [table.clone()]}));
    assert_eq!(m.text, "a &lt;b&gt; | c\nd");
    // Also inside an attachment, and in a forwarded message as a table.
    let r = row(json!({"text": "", "attachments": [{"id": 1, "blocks": [table.clone()]}]}));
    assert!(matches!(
        r.attachments[0].blocks.as_slice(),
        [BlockRow::Table(_)]
    ));
    let r = row(
        json!({"text": "", "attachments": [{"id": 1, "is_share": true,
        "is_msg_unfurl": true, "message_blocks": [{"message": {"blocks": [table]}}]}]}),
    );
    let forward = r.attachments[0].forward.as_ref().unwrap();
    assert!(matches!(forward.blocks.as_slice(), [BlockRow::Table(_)]));
}

#[test]
fn more_rows_show_in_steps() {
    let fold = |rows, presses| {
        let f = table_fold(rows, presses);
        (f.shown, f.more, f.fewer)
    };
    let more = |n: &str| Some(n.to_string());
    assert_eq!(fold(4, 0), (4, None, false));
    assert_eq!(fold(10, 0), (10, None, false));
    assert_eq!(fold(11, 0), (10, more("Show 1 more row"), false));
    assert_eq!(fold(99, 0), (10, more("Show 50 more rows"), false));
    assert_eq!(fold(99, 1), (60, more("Show 39 more rows"), true));
    assert_eq!(fold(99, 2), (99, None, true));
}

#[test]
fn a_table_without_words_leaves_the_messages_text() {
    let table = json!({"type": "table", "rows": [[]]});
    let shown = super::shown(json!({"text": "Report ready", "blocks": [table]}));
    assert_eq!(shown, ["Report ready"]);
}

#[test]
fn a_wrapped_cell_is_as_wide_as_its_longest_line() {
    let lines = raw("a short line\na short line\na short line");
    let width = |wrapped: bool, cell: &Value| {
        let t = view(
            json!({"type": "table", "column_settings": [{"is_wrapped": wrapped}],
            "rows": [[cell]]}),
        );
        t.width()
    };
    let one = width(true, &raw("a short line"));
    assert_eq!(width(true, &lines), one);
    assert!(width(false, &lines) > 2.0 * one);
}
