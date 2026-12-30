//! A table in a message: more rows and fewer, and scrolling a wide one by keyboard.

use crate::support;
use rune::{Key, Mods, Runtime};
use rusty_slack::ui::State;
use slack_core::{BlockRow, Span, TableAlign, TableColumnView, TableLine, TableView, TextStyle};
use std::sync::Arc;
use support::{demo_state, focused_key, has_key, info, launch, press, settle};

fn view(rows: usize, columns: usize) -> TableView {
    let text = |text: String| {
        vec![Span::Text {
            text,
            style: TextStyle::default(),
        }]
    };
    let column = TableColumnView {
        align: TableAlign::Left,
        wrapped: false,
        width: 200.0,
    };
    let line = |r: usize| TableLine {
        cells: (0..columns).map(|c| text(format!("{r}.{c}"))).collect(),
        sentence: format!("row {r}"),
    };
    TableView {
        caption: None,
        columns: vec![column; columns],
        rows: (0..=rows).map(line).collect(),
        label: "Table".into(),
        row_header: None,
    }
}

/// The demo with `table` as the last message's only block, and the block's key.
fn runtime(table: TableView) -> (Runtime<State>, String) {
    let mut state = demo_state();
    let mut ts = String::new();
    state.edit_view(|v| {
        let m = Arc::make_mut(v.messages.last_mut().unwrap());
        ts = m.ts.clone();
        m.spans = Vec::new();
        m.blocks = vec![BlockRow::Table(Arc::new(table))];
    });
    let mut rt = launch(state, true);
    settle(&mut rt);
    (rt, format!("block-m-{ts}-0"))
}

fn x(rt: &Runtime<State>, key: &str) -> f32 {
    info(rt, key)
        .unwrap_or_else(|| panic!("{key} not shown"))
        .rect[0]
}

#[test]
fn more_rows_show_and_fold_back() {
    let (mut rt, key) = runtime(view(70, 2));
    let shown = |rt: &Runtime<State>, n: usize| has_key(rt, &format!("{key}-row-{n}"));
    assert!(shown(&rt, 10) && !shown(&rt, 11));
    assert!(!has_key(&rt, &format!("{key}-fewer")));
    rt.click(&format!("{key}-more"));
    settle(&mut rt);
    assert!(shown(&rt, 60) && !shown(&rt, 61));
    rt.click(&format!("{key}-more"));
    settle(&mut rt);
    assert!(shown(&rt, 70));
    assert!(!has_key(&rt, &format!("{key}-more")));
    rt.click(&format!("{key}-fewer"));
    settle(&mut rt);
    assert!(shown(&rt, 10) && !shown(&rt, 11));
}

#[test]
fn a_button_that_leaves_hands_the_focus_to_the_other() {
    let (mut rt, key) = runtime(view(15, 2));
    let (more, fewer) = (format!("{key}-more"), format!("{key}-fewer"));
    for (from, to) in [(&more, &fewer), (&fewer, &more)] {
        rt.update(|_, tx| tx.focus(from.clone(), true));
        settle(&mut rt);
        support::space(&mut rt);
        settle(&mut rt);
        assert_eq!(focused_key(&rt).as_ref(), Some(to));
    }
}

#[test]
fn a_wide_table_scrolls_by_keyboard() {
    let (mut rt, key) = runtime(view(3, 8));
    let frame = format!("{key}-box");
    let cell = format!("{key}-cell-1-0");
    let start = x(&rt, &cell);
    for _ in 0..200 {
        if focused_key(&rt).as_deref() == Some(frame.as_str()) {
            break;
        }
        press(&mut rt, Key::Tab, Mods::SHIFT);
    }
    assert_eq!(focused_key(&rt).as_deref(), Some(frame.as_str()));
    press(&mut rt, Key::Right, Mods::NONE);
    settle(&mut rt);
    let step = start - x(&rt, &cell);
    assert!(step > 0.0, "{step}");
    press(&mut rt, Key::End, Mods::NONE);
    settle(&mut rt);
    assert!(start - x(&rt, &cell) > step);
    press(&mut rt, Key::Left, Mods::NONE);
    press(&mut rt, Key::Home, Mods::NONE);
    settle(&mut rt);
    assert_eq!(x(&rt, &cell), start);
}

#[test]
fn a_table_that_fits_is_not_a_tab_stop() {
    let (rt, key) = runtime(view(3, 2));
    let frame = info(&rt, &format!("{key}-box")).unwrap();
    assert!(!frame.focusable);
}
