//! Cached messages read from their rows.

use std::sync::Once;

use rusqlite::Error::{FromSqlConversionFailure, IntegralValueOutOfRange, InvalidColumnType};

use crate::{FileRecord, MessageRecord, Result, files};

/// Whether `e` is about one value of a row, not about the read.
pub(crate) fn unreadable(e: &rusqlite::Error) -> bool {
    static NOTED: Once = Once::new();
    let (FromSqlConversionFailure(i, ..)
    | InvalidColumnType(i, ..)
    | IntegralValueOutOfRange(i, _)) = e
    else {
        return false;
    };
    NOTED.call_once(|| eprintln!("rusty-slack: cache: a row has an unreadable column {i}"));
    true
}

/// The rows of `rows` that can be read: one that cannot is left out alone.
pub(crate) fn readable<T>(rows: impl Iterator<Item = rusqlite::Result<T>>) -> Result<Vec<T>> {
    let read = rows.filter(|r| !r.as_ref().is_err_and(unreadable));
    Ok(read.collect::<rusqlite::Result<_>>()?)
}

/// Column `i` read as JSON.
fn json_col<T: serde::de::DeserializeOwned>(r: &rusqlite::Row, i: usize) -> rusqlite::Result<T> {
    let text: String = r.get(i)?;
    serde_json::from_str(&text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}

pub(crate) fn message_row(r: &rusqlite::Row) -> rusqlite::Result<MessageRecord> {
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
