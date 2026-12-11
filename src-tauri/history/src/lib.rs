use anyhow::{bail, Result};
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::Serialize;
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

pub const MAX_TEXT: usize = 256 * 1024;
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_ROWS: usize = 1000;

#[derive(Default)]
pub struct Revision(Option<u64>);
impl Revision {
    pub fn baseline(&mut self, revision: u64) {
        self.0 = Some(revision);
    }
    pub fn changed(&mut self, revision: u64) -> bool {
        self.0.replace(revision) != Some(revision)
    }
}
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: i64,
    pub recency: i64,
    pub text: String,
    pub source: String,
    pub created_at: i64,
    #[serde(skip)]
    pub pruned_through: Option<i64>,
}
impl Entry {
    fn read(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            recency: r.get(4)?,
            text: r.get(1)?,
            source: r.get(2)?,
            created_at: r.get(3)?,
            pruned_through: None,
        })
    }
}
pub fn is_invite(text: &str) -> bool {
    text.trim_start().starts_with("stick-invite:v1:")
}
pub fn validate(text: &str) -> Result<()> {
    if is_invite(text) {
        bail!("Invitation tokens are private and cannot enter clipboard history");
    }
    if text.is_empty() || text.len() > MAX_TEXT {
        bail!("Text must contain 1–262144 UTF-8 bytes");
    }
    Ok(())
}
pub struct History(Connection);
impl History {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let mut db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version == 0 {
            // Keep the immutable payload apart from frequently updated copy metadata.
            // The legacy AUTOINCREMENT sequence includes entries deleted before migration.
            tx.execute_batch("
                CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY AUTOINCREMENT,text TEXT NOT NULL,source TEXT NOT NULL,created INTEGER NOT NULL,size INTEGER NOT NULL);
                CREATE TABLE IF NOT EXISTS seen(id INTEGER PRIMARY KEY,peer TEXT NOT NULL,event TEXT NOT NULL,UNIQUE(peer,event));
                CREATE TABLE IF NOT EXISTS peers(id INTEGER PRIMARY KEY,identity TEXT NOT NULL UNIQUE,name TEXT NOT NULL);
                DROP TRIGGER IF EXISTS added;
                DROP TRIGGER IF EXISTS removed;
                ALTER TABLE history RENAME TO old_history;
                DROP TABLE IF EXISTS totals;
                CREATE TABLE totals(id INTEGER PRIMARY KEY,bytes INTEGER NOT NULL,rows INTEGER NOT NULL,clock INTEGER NOT NULL);
                INSERT INTO totals VALUES(1,0,0,COALESCE((SELECT seq FROM sqlite_sequence WHERE name='old_history'),0));
                CREATE TABLE history(id INTEGER PRIMARY KEY,text TEXT NOT NULL UNIQUE,size INTEGER NOT NULL);
                CREATE TABLE latest(id INTEGER PRIMARY KEY REFERENCES history,source TEXT NOT NULL,created INTEGER NOT NULL,recency INTEGER NOT NULL UNIQUE);
                CREATE TRIGGER added AFTER INSERT ON history BEGIN UPDATE totals SET bytes=bytes+NEW.size, rows=rows+1 WHERE id=1; END;
                CREATE TRIGGER removed AFTER DELETE ON history BEGIN DELETE FROM latest WHERE id=OLD.id; UPDATE totals SET bytes=bytes-OLD.size, rows=rows-1 WHERE id=1; END;
                INSERT INTO history SELECT max(id),text,length(CAST(text AS BLOB)) FROM old_history GROUP BY text;
                INSERT INTO latest SELECT h.id,o.source,o.created,h.id FROM history h JOIN old_history o ON o.id=h.id;
                DROP TABLE old_history;
                PRAGMA user_version=1;
            ")?;
        } else if version != 1 {
            bail!("Unsupported history schema version {version}");
        }
        tx.commit()?;
        Ok(Self(db))
    }
    pub fn append(
        &mut self,
        text: &str,
        source: &str,
        remote: Option<(&str, &str)>,
    ) -> Result<Option<Entry>> {
        validate(text)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if let Some((peer, event)) = remote {
            if tx.execute(
                "INSERT OR IGNORE INTO seen(peer,event) VALUES (?,?)",
                params![peer, event],
            )? == 0
            {
                return Ok(None);
            }
            tx.execute(
                "DELETE FROM seen WHERE id <= (SELECT MAX(id) FROM seen)-8192",
                [],
            )?;
        }
        let created_at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
        let recency: i64 = tx.query_row(
            "UPDATE totals SET clock=clock+1 WHERE id=1 RETURNING clock",
            [],
            |r| r.get(0),
        )?;
        let existing = tx
            .query_row("SELECT id FROM history WHERE text=?", [text], |r| {
                r.get::<_, i64>(0)
            })
            .optional()?;
        let id = existing.unwrap_or(recency);
        if existing.is_none() {
            tx.execute(
                "INSERT INTO history(id,text,size) VALUES(?,?,?)",
                params![id, text, text.len()],
            )?;
        }
        tx.execute(
            "INSERT INTO latest(id,source,created,recency) VALUES(?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET source=excluded.source,
               created=excluded.created,recency=excluded.recency",
            params![id, source, created_at, recency],
        )?;
        let mut pruned_through = None;
        while tx.query_row(
            "SELECT bytes>? OR rows>? FROM totals WHERE id=1",
            params![MAX_BYTES, MAX_ROWS],
            |r| r.get::<_, bool>(0),
        )? {
            let (old_id, old_recency): (i64, i64) = tx.query_row(
                "SELECT id,recency FROM latest ORDER BY recency LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            tx.execute("DELETE FROM history WHERE id=?", [old_id])?;
            pruned_through = Some(old_recency);
        }
        tx.commit()?;
        Ok(Some(Entry {
            id,
            recency,
            text: text.into(),
            source: source.into(),
            created_at,
            pruned_through,
        }))
    }
    pub fn remember_peer(&mut self, identity: &str, name: &str) -> Result<()> {
        let tx = self.0.transaction()?;
        tx.execute("INSERT INTO peers(identity,name) VALUES(?,?) ON CONFLICT(identity) DO UPDATE SET name=excluded.name WHERE peers.name!=excluded.name",params![identity,name])?;
        tx.execute(
            "DELETE FROM peers WHERE id <= (SELECT MAX(id) FROM peers)-128",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }
    pub fn known_peers(&self) -> Result<Vec<(String, String)>> {
        let mut stmt = self
            .0
            .prepare("SELECT identity,name FROM peers ORDER BY id")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn list(&self, query: &str, before: Option<i64>, limit: u32) -> Result<Vec<Entry>> {
        let mut stmt = self.0.prepare_cached(
            "SELECT id,text,source,created,recency FROM latest JOIN history USING(id)
             WHERE recency<?1 AND (?2='' OR instr(lower(text),lower(?2))>0)
             ORDER BY recency DESC LIMIT ?3",
        )?;
        let rows = stmt.query_map(
            params![before.unwrap_or(i64::MAX), query, limit.min(100)],
            Entry::read,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    /// Limit both the row count and the UTF-8 text materialized by quick paste.
    pub fn previews(&self, query: &str) -> Result<Vec<(i64, String)>> {
        let sql = if query.is_empty() {
            "SELECT id,substr(text,1,96) FROM latest JOIN history USING(id) ORDER BY recency DESC LIMIT 20"
        } else {
            "SELECT id,substr(text,1,96) FROM latest JOIN history USING(id) WHERE instr(lower(text),lower(?1))>0 ORDER BY recency DESC LIMIT 20"
        };
        let mut stmt = self.0.prepare_cached(sql)?;
        let mut rows = if query.is_empty() {
            stmt.query([])?
        } else {
            stmt.query([query])?
        };
        let mut result = Vec::new();
        while let Some(row) = rows.next()? {
            result.push((row.get(0)?, row.get(1)?));
        }
        Ok(result)
    }
    pub fn get(&self, id: i64) -> Result<String> {
        Ok(self
            .0
            .query_row("SELECT text FROM history WHERE id=?", [id], |r| r.get(0))?)
    }
    pub fn delete(&mut self, id: i64) -> Result<()> {
        self.0.execute("DELETE FROM history WHERE id=?", [id])?;
        Ok(())
    }
}
