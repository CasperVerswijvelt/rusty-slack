//! Cached messages read from their rows.

use std::sync::Once;

use rusqlite::Error::{FromSqlConversionFailure, IntegralValueOutOfRange, InvalidColumnType};

use crate::{FileRecord, MessageRecord, Result, files};

/// The message of row `r`, `None` for a row that cannot be read: it is left out alone, and
/// comes back with the next page from Slack.
pub(crate) fn message_row(r: &rusqlite::Row) -> rusqlite::Result<Option<MessageRecord>> {
    static NOTED: Once = Once::new();
    match message_from_row(r) {
        Err(
            FromSqlConversionFailure(i, ..)
            | InvalidColumnType(i, ..)
            | IntegralValueOutOfRange(i, _),
        ) => {
            NOTED.call_once(|| {
                eprintln!("rusty-slack: cache: a message has an unreadable column {i}")
            });
            Ok(None)
        }
        other => other.map(Some),
    }
}

/// The messages of `rows` that can be read.
pub(crate) fn readable(
    rows: impl Iterator<Item = rusqlite::Result<Option<MessageRecord>>>,
) -> Result<Vec<MessageRecord>> {
    Ok(rows
        .filter_map(rusqlite::Result::transpose)
        .collect::<rusqlite::Result<_>>()?)
}

/// Column `i` read as JSON.
fn json_col<T: serde::de::DeserializeOwned>(r: &rusqlite::Row, i: usize) -> rusqlite::Result<T> {
    let text: String = r.get(i)?;
    serde_json::from_str(&text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn message_from_row(r: &rusqlite::Row) -> rusqlite::Result<MessageRecord> {
    let mut files: Vec<FileRecord> = json_col(r, 11)?;
    let files_deleted = files::take_mark(&mut files);
    Ok(MessageRecord {
        channel: r.get(0)?,
        ts: r.get(1)?,
        user: r.get(2)?,
        text: r.get(3)?,
        edited: r.get(4)?,
        reply_count: r.get(5)?,
        subtype: r.get(6)?,
        author_name: r.get(7)?,
        thread_ts: r.get(8)?,
        latest_reply: r.get(9)?,
        reply_users: json_col(r, 19)?,
        reactions: json_col(r, 10)?,
        files,
        files_deleted,
        attachments: json_col(r, 12)?,
        blocks: json_col(r, 13)?,
        pinned_to: json_col(r, 14)?,
        rich_text: json_col(r, 15)?,
        bot: json_col(r, 16)?,
        bot_id: r.get(17)?,
        app_id: r.get(18)?,
        root: match r.get::<_, Option<String>>(20)? {
            Some(_) => Some(json_col(r, 20)?),
            None => None,
        },
    })
}
