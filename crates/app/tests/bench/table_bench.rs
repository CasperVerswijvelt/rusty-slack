//! A 200 x 20 table fully expanded: the last press, then flicks over it. `#[ignore]`d.
//!
//! Run: `cargo nextest run --release -p rusty-slack --test bench table_bench:: --run-ignored only
//! --no-capture`

use crate::scroll_bench::{demo_runtime, scroll};
use crate::support::{click, has_key, settle, wait};
use slack_core::{BlockRow, Span, TableAlign, TableColumnView, TableLine, TableView, TextStyle};
use std::sync::Arc;
use std::time::Instant;

fn view() -> TableView {
    let line = |r: usize| TableLine {
        cells: (0..20)
            .map(|c| {
                vec![Span::Text {
                    text: format!("cell {r}.{c}"),
                    style: TextStyle::default(),
                }]
            })
            .collect(),
        sentence: format!("row {r}"),
    };
    TableView {
        caption: None,
        columns: vec![
            TableColumnView {
                align: TableAlign::Left,
                wrapped: false,
                width: 90.0,
            };
            20
        ],
        rows: (0..=200).map(line).collect(),
        label: "Table, 200 rows, 20 columns".into(),
        row_header: None,
    }
}

#[test]
#[ignore]
fn table_of_200_rows() {
    let mut rt = demo_runtime((1200.0, 800.0));
    wait(&mut rt, "messages", |s| !s.view_state().messages.is_empty());
    settle(&mut rt);
    let mut ts = String::new();
    rt.state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        ts = m.ts.clone();
        m.spans = Vec::new();
        m.blocks = vec![BlockRow::Table(Arc::new(view()))];
    });
    rt.invalidate();
    settle(&mut rt);
    let key = format!("block-m-{ts}-0");
    let more = format!("{key}-more");
    let mut last = 0.0;
    while has_key(&rt, &more) {
        let t = Instant::now();
        click(&mut rt, &more);
        last = t.elapsed().as_secs_f64() * 1000.0;
        settle(&mut rt);
    }
    assert!(has_key(&rt, &format!("{key}-row-200")));
    println!("last press to 200 rows: {last:.1} ms");
    scroll(
        &mut rt,
        "200 x 20 table",
        800.0,
        400.0,
        &[1.0, 1.0, -1.0, -1.0],
    );
}
