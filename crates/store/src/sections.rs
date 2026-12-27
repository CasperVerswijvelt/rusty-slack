//! Sidebar sections, prefs, the collapsed set and the local arrangement.

use crate::rows::readable;
use crate::{Result, SectionRecord, Store};
use rusqlite::{OptionalExtension, params};

impl Store {
    /// Makes `sections` the whole list, in this order.
    pub fn replace_sections(&self, sections: &[SectionRecord]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM sections", [])?;
        tx.execute("DELETE FROM section_channels", [])?;
        {
            let mut sec = tx.prepare(
                "INSERT OR REPLACE INTO sections (id, name, emoji, kind, next_id, position)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            let mut chan = tx.prepare(
                "INSERT OR IGNORE INTO section_channels (section_id, channel_id, position)
                 VALUES (?1, ?2, ?3)",
            )?;
            for (i, s) in sections.iter().enumerate() {
                sec.execute(params![s.id, s.name, s.emoji, s.kind, s.next_id, i as i64])?;
                for (j, c) in s.channel_ids.iter().enumerate() {
                    chan.execute(params![s.id, c, j as i64])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// The stored sections in list order; empty when none were stored.
    pub fn sections(&self) -> Result<Vec<SectionRecord>> {
        let mut st = self
            .conn
            .prepare("SELECT id, name, emoji, kind, next_id FROM sections ORDER BY position")?;
        let mut sections = readable(st.query_map([], |r| {
            Ok(SectionRecord {
                id: r.get(0)?,
                name: r.get(1)?,
                emoji: r.get(2)?,
                kind: r.get(3)?,
                next_id: r.get(4)?,
                channel_ids: Vec::new(),
            })
        })?)?;
        let mut st = self.conn.prepare(
            "SELECT section_id, channel_id FROM section_channels ORDER BY section_id, position",
        )?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?;
        for (section, channel) in readable(rows)? {
            if let Some(s) = sections.iter_mut().find(|s| s.id == section) {
                s.channel_ids.push(channel);
            }
        }
        Ok(sections)
    }

    pub fn set_pref(&self, name: &str, value: &str) -> Result<()> {
        let (name, value) = (name.to_string(), value.to_string());
        self.set_row(format!("pref:{name}"), move |db| {
            let sql = "INSERT OR REPLACE INTO prefs (name, value) VALUES (?1, ?2)";
            db.execute(sql, params![name, value])
        })
    }

    pub fn pref(&self, name: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM prefs WHERE name = ?1",
                params![name],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Keeps `value` of the local sidebar arrangement, through a schema reset too.
    pub fn set_sidebar_local(&self, name: &str, value: &str) -> Result<()> {
        let (name, value) = (name.to_string(), value.to_string());
        self.set_row(format!("sidebar:{name}"), move |db| {
            let sql = "INSERT OR REPLACE INTO sidebar_local (name, value) VALUES (?1, ?2)";
            db.execute(sql, params![name, value])
        })
    }

    pub fn sidebar_local(&self, name: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT value FROM sidebar_local WHERE name = ?1",
                params![name],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Collapses or expands section `section_id`.
    pub fn set_collapsed(&self, section_id: &str, collapsed: bool) -> Result<()> {
        let sql = if collapsed {
            "INSERT OR IGNORE INTO collapsed (section_id) VALUES (?1)"
        } else {
            "DELETE FROM collapsed WHERE section_id = ?1"
        };
        let id = section_id.to_string();
        self.set_row(format!("collapsed:{id}"), move |db| {
            db.execute(sql, params![id])
        })
    }

    /// The collapsed section ids, sorted.
    pub fn collapsed(&self) -> Result<Vec<String>> {
        let mut st = self
            .conn
            .prepare("SELECT section_id FROM collapsed ORDER BY section_id")?;
        let rows = st.query_map([], |r| r.get(0))?;
        readable(rows)
    }
}
