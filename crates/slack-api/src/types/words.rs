//! What a block or element this client does not draw says, as mrkdwn. Only keys known to hold
//! words are read: never raw JSON, an id or a control's value.

use serde_json::Value;

use super::blocks::BlockText;
use super::value::{list_at, list_of, str_at};

/// Deeper than this nothing is read.
const MAX_DEPTH: usize = 16;

/// Read in this order, each on a line of its own.
const KEYS: [&str; 9] = [
    "title",
    "subtitle",
    "label",
    "text",
    "description",
    "body",
    "fields",
    "elements",
    "rows",
];

/// Read when none of [`KEYS`] says anything.
const LAST: [&str; 3] = ["fallback", "alt_text", "name"];

/// The words of `v`; `None` when it has none.
pub(super) fn words(v: &Value) -> Option<BlockText> {
    let kind = v.get("type").and_then(Value::as_str);
    // Markdown is not mrkdwn: it shows as written.
    let written = str_at(v, "text").filter(|_| kind == Some("markdown"));
    let mrkdwn = written.is_none();
    let text = written.unwrap_or_else(|| match kind {
        Some("video") => {
            let title = said(v.get("title").unwrap_or(&Value::Null), MAX_DEPTH);
            let url = str_at(v, "title_url").or_else(|| str_at(v, "video_url"));
            let about = said(v.get("description").unwrap_or(&Value::Null), MAX_DEPTH);
            lines([linked(url, title), about])
        }
        Some("call") => {
            let call = v.pointer("/call/v1").unwrap_or(&Value::Null);
            let name = str_at(call, "name").unwrap_or_else(|| "Call".into());
            linked(str_at(call, "join_url"), escape(&name))
        }
        _ => said(v, MAX_DEPTH),
    });
    (!text.trim().is_empty()).then_some(BlockText {
        text,
        mrkdwn,
        emoji: true,
    })
}

/// What a message without a `text` says, as mrkdwn: its blocks, else its attachments.
pub(super) fn words_of_message(v: &Value) -> Option<String> {
    let of_blocks = |v: &Value| {
        let blocks = list_at(v, "blocks").into_iter();
        lines(blocks.filter_map(|b| Some(words(b)?.text)))
    };
    let of_attachment = |a: &Value| {
        let own = ["title", "text"].map(|k| str_at(a, k).unwrap_or_default());
        let fallback = || str_at(a, "fallback").unwrap_or_default();
        [lines(own), of_blocks(a), fallback()]
            .into_iter()
            .find(|s| !s.trim().is_empty())
    };
    let text = match of_blocks(v) {
        none if none.is_empty() => {
            lines((list_at(v, "attachments").into_iter()).filter_map(of_attachment))
        }
        found => found,
    };
    (!text.is_empty()).then_some(text)
}

fn said(v: &Value, depth: usize) -> String {
    if depth == 0 {
        return String::new();
    }
    if let Some(s) = v.as_str() {
        return escape(s);
    }
    if let Some(list) = list_of(v) {
        return lines(list.into_iter().map(|e| said(e, depth - 1)));
    }
    let at = |key: &str| str_at(v, key);
    let token = match at("type").unwrap_or_default().as_str() {
        "mrkdwn" => at("text"),
        "user" => at("user_id").map(|id| format!("<@{id}>")),
        "channel" => at("channel_id").map(|id| format!("<#{id}>")),
        "usergroup" => at("usergroup_id").map(|id| format!("<!subteam^{id}>")),
        "broadcast" => at("range").map(|r| format!("<!{r}>")),
        "emoji" => at("name").map(|n| format!(":{n}:")),
        "link" => at("url").map(|u| linked(Some(u), escape(&at("text").unwrap_or_default()))),
        "raw_number" => at("text").map(|t| escape(&t)).or_else(|| {
            let value = v.get("value").filter(|n| n.is_number());
            value.map(Value::to_string)
        }),
        "rich_text_section" | "rich_text_quote" | "rich_text_preformatted" => {
            let inline = list_at(v, "elements");
            Some(inline.into_iter().map(|e| said(e, depth - 1)).collect())
        }
        "action_cell" => action_shown(v).map(|s| said(s, depth - 1)),
        "table" | "data_table" => {
            let cells = |row: &Value| -> Vec<String> {
                let cells = list_of(row).unwrap_or_default().into_iter();
                (cells.map(|c| said(c, depth - 1).replace('\n', " "))).collect()
            };
            let rows: Vec<_> = list_at(v, "rows").into_iter().map(cells).collect();
            // Else the separators alone would hide the message's `text`.
            if rows.iter().flatten().all(|c| c.trim().is_empty()) {
                Some(String::new())
            } else {
                let caption = v.get("caption").map(|c| said(c, depth - 1));
                let rows = rows.iter().map(|cells| cells.join(" | "));
                Some(lines(caption.into_iter().chain(rows)))
            }
        }
        _ => None,
    };
    let read = |keys: &[&str]| {
        lines(
            keys.iter()
                .filter_map(|k| Some(said(v.get(*k)?, depth - 1))),
        )
    };
    token.unwrap_or_else(|| match read(&KEYS) {
        none if none.is_empty() => read(&LAST),
        found => found,
    })
}

/// What an `action_cell` shows: its `fallback`, else what its button says.
pub(super) fn action_shown(v: &Value) -> Option<&Value> {
    let fallback = v.get("fallback");
    fallback
        .filter(|f| f.is_object() || f.is_string())
        .or_else(|| v.pointer("/element/text"))
}

fn lines(parts: impl IntoIterator<Item = String>) -> String {
    let parts = parts.into_iter().filter(|p| !p.trim().is_empty());
    parts.collect::<Vec<_>>().join("\n")
}

/// `label`, which is mrkdwn, as a link to `url` when there is one.
fn linked(url: Option<String>, label: String) -> String {
    match url {
        Some(url) if label.is_empty() => format!("<{}>", escape(&url)),
        Some(url) => format!("<{}|{}>", escape(&url), label.replace('\n', " ")),
        None => label,
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
