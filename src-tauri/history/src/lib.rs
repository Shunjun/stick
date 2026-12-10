use anyhow::{bail, Result};
use rusqlite::{params, Connection, Row};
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
        let db = Connection::open(path)?;
        db.execute_batch("PRAGMA journal_mode=WAL;
          CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY AUTOINCREMENT,text TEXT NOT NULL,source TEXT NOT NULL,created INTEGER NOT NULL,size INTEGER NOT NULL);
          CREATE TABLE IF NOT EXISTS seen(id INTEGER PRIMARY KEY,peer TEXT NOT NULL,event TEXT NOT NULL,UNIQUE(peer,event));
          CREATE TABLE IF NOT EXISTS peers(id INTEGER PRIMARY KEY,identity TEXT NOT NULL UNIQUE,name TEXT NOT NULL);
          CREATE TABLE IF NOT EXISTS totals(id INTEGER PRIMARY KEY,bytes INTEGER NOT NULL,rows INTEGER NOT NULL);
          INSERT OR IGNORE INTO totals VALUES(1,0,0);
          CREATE TRIGGER IF NOT EXISTS added AFTER INSERT ON history BEGIN UPDATE totals SET bytes=bytes+NEW.size, rows=rows+1 WHERE id=1; END;
          CREATE TRIGGER IF NOT EXISTS removed AFTER DELETE ON history BEGIN UPDATE totals SET bytes=bytes-OLD.size, rows=rows-1 WHERE id=1; END;")?;
        Ok(Self(db))
    }
    pub fn append(
        &mut self,
        text: &str,
        source: &str,
        remote: Option<(&str, &str)>,
    ) -> Result<Option<Entry>> {
        validate(text)?;
        let tx = self.0.transaction()?;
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
        tx.execute(
            "INSERT INTO history(text,source,created,size) VALUES(?,?,?,?)",
            params![text, source, created_at, text.len()],
        )?;
        let id = tx.last_insert_rowid();
        let mut pruned_through = None;
        while tx.query_row(
            "SELECT bytes>? OR rows>? FROM totals WHERE id=1",
            params![MAX_BYTES, MAX_ROWS],
            |r| r.get::<_, bool>(0),
        )? {
            pruned_through = Some(tx.query_row(
                "DELETE FROM history WHERE id=(SELECT MIN(id) FROM history) RETURNING id",
                [],
                |r| r.get(0),
            )?);
        }
        tx.commit()?;
        Ok(Some(Entry {
            id,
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
        let mut stmt=self.0.prepare("SELECT id,text,source,created FROM history WHERE id<? AND instr(lower(text),lower(?))>0 ORDER BY id DESC LIMIT ?")?;
        let rows = stmt.query_map(
            params![before.unwrap_or(i64::MAX), query, limit.min(100)],
            Entry::read,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    /// Limit both the row count and the UTF-8 text materialized by quick paste.
    pub fn previews(&self, query: &str) -> Result<Vec<(i64, String)>> {
        let sql = if query.is_empty() {
            "SELECT id,substr(text,1,96) FROM history ORDER BY id DESC LIMIT 20"
        } else {
            "SELECT id,substr(text,1,96) FROM history WHERE instr(lower(text),lower(?1))>0 ORDER BY id DESC LIMIT 20"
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
