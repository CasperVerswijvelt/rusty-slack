//! Tables, as apps post them, above the cards of #app-controls: a small one, a wide one with
//! alignment, numbers and wrapped cells, one of 99 rows and one inside an attachment.

use super::links::BOT;
use super::*;
use serde_json::{Value, json};
use slack_api::{RichTextBlock, Table, TableAlign, TableCell, TableColumn};
use slack_store::{TableAlignRecord, TableCellRecord, TableRecord};

fn raw(t: &str) -> Value {
    json!({"type": "raw_text", "text": t})
}

fn number(value: f64, text: &str) -> Value {
    json!({"type": "raw_number", "value": value, "text": text})
}

fn rich(elements: Value) -> Value {
    json!({"type": "rich_text",
        "elements": [{"type": "rich_text_section", "elements": elements}]})
}

fn row(cells: &[&str]) -> Value {
    cells.iter().map(|c| raw(c)).collect()
}

fn small() -> Value {
    json!({"type": "table", "column_settings": [{}, {}, {"align": "right"}], "rows": [
        row(&["Service", "State", "Instances"]),
        row(&["api", "Healthy", "12"]),
        row(&["worker", "Healthy", "8"]),
        row(&["search", "Degraded", "3"]),
    ]})
}

fn wide() -> Value {
    let settings = json!([{}, {"align": "center"}, {"align": "right"}, {"align": "right"},
        {"is_wrapped": true}, {}, {}, {}]);
    let owner = rich(json!([{"type": "user", "user_id": MAIN.self_id()}]));
    let link = rich(
        json!([{"type": "link", "url": "https://example.com/runbook",
        "text": "Runbook"}]),
    );
    let notes = "Latency rose after the Tuesday release and has not come back down yet.";
    json!({"type": "table", "column_settings": settings, "rows": [
        row(&["Region", "Status", "Requests", "Cost", "Notes", "Owner", "Docs",
            "Last deployment"]),
        [raw("eu-west"), raw("OK"), number(1204000.0, "1,204,000"), number(12.5, "$12.50"),
            raw("Nothing to report."), owner.clone(), link.clone(),
            raw("Monday 14 December, 09:12")],
        [raw("us-east"), raw("Slow"), number(988000.0, "988,000"), number(1048.0, "$1,048.00"),
            raw(notes), owner, link, raw("Tuesday 8 December, 17:40 by the release train")],
        [raw("ap-south"), raw("OK"), number(73000.0, "73,000")],
    ]})
}

fn long() -> Value {
    let head = std::iter::once(row(&["Build", "Branch", "Minutes"]));
    let rows = (1..100).map(|i| {
        let branch = if i % 3 == 0 { "main" } else { "feature" };
        row(&[
            &format!("#{}", 4200 + i),
            branch,
            &(3 + i * 7 % 11).to_string(),
        ])
    });
    let rows: Vec<Value> = head.chain(rows).collect();
    json!({"type": "table", "column_settings": [{}, {}, {"align": "right"}], "rows": rows})
}

fn deals() -> Value {
    let button = json!({"type": "button", "text": {"type": "plain_text", "text": "Open"}});
    json!({"type": "data_table", "caption": "Open reviews", "rows": [
        row(&["Change", "Waiting on", "Action"]),
        [raw("Faster search"), raw("Grace"),
            {"type": "action_cell", "element": button, "fallback": raw("Review")}],
        [raw("New sidebar"), raw("Ada"), {"type": "action_cell", "element": button}],
    ]})
}

/// The messages, oldest first, the last one before `end`.
pub(super) fn messages(end: i64) -> Vec<MessageRecord> {
    let posts = [
        json!({"blocks": [small()]}),
        json!({"blocks": [wide()]}),
        json!({"blocks": [long()]}),
        json!({"attachments": [{"id": 1, "color": "1d9bd1", "blocks": [deals()]}]}),
    ];
    let count = posts.len() as i64;
    let sent = posts.into_iter().enumerate().map(|(i, mut m)| {
        m["ts"] = format!("{}.000100", end - (count - i as i64) * 420).into();
        m["user"] = BOT.into();
        m["text"] = "".into();
        m["bot_id"] = super::apps::APPS_BOT.into();
        m["app_id"] = "ADEMO16".into();
        serde_json::from_value(m).expect("a demo table reads as a message")
    });
    let mut out = crate::sync::records(super::apps::APPS, sent.collect());
    for m in &mut out {
        m.author_name = None;
    }
    out
}

/// A cached table as the API gives it, for the demo's history.
pub(super) fn api_table(t: TableRecord) -> Table {
    let cell = |c| match c {
        TableCellRecord::Text(t) => TableCell::Text(t),
        TableCellRecord::Mrkdwn(t) => TableCell::Mrkdwn(t),
        TableCellRecord::Rich(v) => serde_json::from_value::<RichTextBlock>(v)
            .map_or_else(|_| TableCell::Text(String::new()), TableCell::Rich),
    };
    let columns = t.columns.into_iter().map(|c| TableColumn {
        align: match c.align {
            TableAlignRecord::Left => TableAlign::Left,
            TableAlignRecord::Center => TableAlign::Center,
            TableAlignRecord::Right => TableAlign::Right,
        },
        wrapped: c.wrapped,
    });
    Table {
        words: t.words,
        caption: t.caption,
        columns: columns.collect(),
        rows: (t.rows.into_iter())
            .map(|r| r.into_iter().map(cell).collect())
            .collect(),
        row_header: t.row_header,
    }
}
