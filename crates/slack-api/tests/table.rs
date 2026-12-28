//! `table` and `data_table` blocks: columns, each kind of cell, and the words beside them.

use serde_json::{Value, json};
use slack_api::{Block, Message, Table, TableAlign, TableCell, TableColumn};

fn block(v: Value) -> Block {
    let m: Message = serde_json::from_value(json!({"ts": "1.000100", "blocks": [v]})).unwrap();
    m.blocks.unwrap().pop().unwrap()
}

fn table(v: Value) -> Table {
    match block(v.clone()) {
        Block::Table(t) => *t,
        other => panic!("{v}: {other:?}"),
    }
}

fn raw(t: &str) -> Value {
    json!({"type": "raw_text", "text": t})
}

fn text(t: &str) -> TableCell {
    TableCell::Text(t.into())
}

#[test]
fn a_table_keeps_its_columns_and_each_kind_of_cell() {
    let t = table(json!({"type": "table",
    "column_settings": [{"is_wrapped": true}, {"align": "right"}, {}, null,
        {"align": "center"}],
    "rows": [
        [raw("Header A"), raw("Header B")],
        [raw("a <b>"), {"type": "raw_number", "value": 12.5, "text": "$12.50"}],
        [{"type": "raw_number", "value": 3}],
        [{"type": "rich_text", "elements": [{"type": "rich_text_section",
            "elements": [{"type": "text", "text": "1B"}]}]},
         {"type": "future", "text": "x & y"}, null],
    ]}));
    let column = |align, wrapped| TableColumn { align, wrapped };
    assert_eq!(
        t.columns,
        [
            column(TableAlign::Left, true),
            column(TableAlign::Right, false),
            column(TableAlign::Left, false),
            column(TableAlign::Left, false),
            column(TableAlign::Center, false),
        ]
    );
    assert_eq!(t.rows[0], [text("Header A"), text("Header B")]);
    assert_eq!(t.rows[1], [text("a <b>"), text("$12.50")]);
    assert_eq!(t.rows[2], [text("3")]);
    assert!(matches!(t.rows[3][0], TableCell::Rich(_)));
    assert_eq!(t.rows[3][1], TableCell::Mrkdwn("x &amp; y".into()));
    assert_eq!(t.rows[3][2], text(""));
    assert_eq!((t.caption, t.row_header), (None, None));
    assert_eq!(
        t.words,
        "Header A | Header B\na &lt;b&gt; | $12.50\n3\n1B | x &amp; y | "
    );
}

#[test]
fn a_data_table_has_a_caption_a_row_header_and_action_cells() {
    let button = json!({"type": "button", "text": {"type": "plain_text", "text": "Open"}});
    let t = table(
        json!({"type": "data_table", "caption": "Open deals", "page_size": 5,
        "rows": [
            [raw("Name"), raw("Do")],
            [raw("Acme"), {"type": "action_cell", "element": button, "fallback": raw("Review")}],
            [raw("Globex"), {"type": "action_cell", "element": button}],
        ]}),
    );
    assert_eq!(t.caption.as_deref(), Some("Open deals"));
    assert_eq!(t.row_header, Some(0));
    assert_eq!(t.rows[1][1], text("Review"));
    assert_eq!(t.rows[2][1], text("Open"));
    assert_eq!(
        t.words,
        "Open deals\nName | Do\nAcme | Review\nGlobex | Open"
    );
    let second = json!({"type": "data_table", "row_header_column_index": 1,
        "rows": [[raw("a"), raw("b")]]});
    assert_eq!(table(second).row_header, Some(1));
}

#[test]
fn a_table_is_cut_at_slacks_limits() {
    let row: Vec<Value> = (0..30).map(|_| raw("x")).collect();
    let rows = |n: usize| vec![json!(row); n];
    let t = table(json!({"type": "table", "rows": rows(150)}));
    assert_eq!((t.rows.len(), t.rows[0].len()), (100, 20));
    let t = table(json!({"type": "data_table", "rows": rows(250)}));
    assert_eq!(t.rows.len(), 201);
}

#[test]
fn an_unknown_shape_is_text_as_before() {
    let mixed = json!({"type": "table", "rows": [[raw("a")], "not a row"]});
    assert!(matches!(block(mixed), Block::Section { .. }));
    let none = json!({"type": "table", "rows": ["not cells"]});
    assert_eq!(block(none), Block::Other);
    assert_eq!(block(json!({"type": "table", "rows": []})), Block::Other);
}

#[test]
fn a_table_without_words_is_no_block() {
    let empty = json!({"type": "table", "rows": [[]]});
    assert_eq!(block(empty), Block::Other);
    let blank = json!({"type": "table", "rows": [[raw(""), raw(" ")], [raw(""), raw("")]]});
    assert_eq!(block(blank), Block::Other);
}

#[test]
fn a_raw_numbers_text_is_escaped_in_the_words() {
    let number = json!({"type": "raw_number", "value": 1, "text": "<!here>"});
    let t = table(json!({"type": "table", "rows": [[number]]}));
    assert_eq!(t.rows[0], [text("<!here>")]);
    assert_eq!(t.words, "&lt;!here&gt;");
}

#[test]
fn an_action_cell_reads_the_same_in_cells_and_words() {
    let button = json!({"type": "button", "text": {"type": "plain_text", "text": "Open"}});
    for (fallback, said) in [(json!("Review"), "Review"), (Value::Null, "Open")] {
        let cell = json!({"type": "action_cell", "element": button, "fallback": fallback});
        let t = table(json!({"type": "data_table", "rows": [[cell]]}));
        assert_eq!((&t.rows[0][0], t.words.as_str()), (&text(said), said));
    }
}
