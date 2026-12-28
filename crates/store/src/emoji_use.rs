//! How often you used each emoji. Private: never log the names.

use crate::kept::Keep;
use crate::rows::readable;
use crate::{EmojiUseRecord, Result, Store};
use rusqlite::params;

impl Store {
    /// Makes `used` the whole table.
    pub fn replace_emoji_use(&self, used: &[EmojiUseRecord]) -> Result<()> {
        let used = used.to_vec();
        self.keep(vec![Keep::new("emoji_use", move |db| {
            db.execute("DELETE FROM emoji_use", [])?;
            for u in &used {
                db.execute(
                    "INSERT INTO emoji_use (name, count, used_at) VALUES (?1, ?2, ?3)",
                    params![u.name, u.count, u.used_at],
                )?;
            }
            Ok(())
        })])
    }

    pub fn emoji_use(&self) -> Result<Vec<EmojiUseRecord>> {
        let mut st = self
            .conn
            .prepare("SELECT name, count, used_at FROM emoji_use ORDER BY name")?;
        let rows = st.query_map([], |r| {
            Ok(EmojiUseRecord {
                name: r.get(0)?,
                count: r.get(1)?,
                used_at: r.get(2)?,
            })
        })?;
        readable(rows)
    }
}
