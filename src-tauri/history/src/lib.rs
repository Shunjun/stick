mod content;
mod pictures;
mod settings;
use anyhow::{bail, Result};
pub use content::*;
use rusqlite::{params, Connection, OptionalExtension, Row, TransactionBehavior};
use serde::Serialize;
pub use settings::{Edge, Settings};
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
    pub kind: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<String>,
    pub created_at: i64,
    #[serde(skip)]
    pub pruned_through: Option<i64>,
    #[serde(skip)]
    pub evicted_ids: Vec<i64>,
}
impl Entry {
    fn read(r: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: r.get(0)?,
            recency: r.get(4)?,
            text: r.get(1)?,
            source: r.get(2)?,
            kind: r.get(5)?,
            detail: r.get(6)?,
            thumbnail: r.get(7)?,
            icon: r.get(8)?,
            remote: r.get(9)?,
            created_at: r.get(3)?,
            pruned_through: None,
            evicted_ids: Vec::new(),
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
        } else if version > 3 {
            bail!("Unsupported history schema version {version}");
        }
        if version < 2 {
            // Text remains unique and byte-exact. Pictures have NULL text and a separate
            // binary payload that is never read by search or sent to the network.
            tx.execute_batch("
                CREATE TABLE items(id INTEGER PRIMARY KEY, text TEXT UNIQUE, size INTEGER NOT NULL,
                    kind TEXT NOT NULL, detail TEXT NOT NULL);
                CREATE TABLE activity(id INTEGER PRIMARY KEY REFERENCES items ON DELETE CASCADE,
                    source TEXT NOT NULL, created INTEGER NOT NULL, recency INTEGER NOT NULL UNIQUE, icon TEXT);
                CREATE TABLE pictures(id INTEGER PRIMARY KEY REFERENCES items ON DELETE CASCADE,
                    hash BLOB NOT NULL UNIQUE, png BLOB NOT NULL, thumbnail TEXT NOT NULL);
                CREATE TABLE preferences(name TEXT PRIMARY KEY, enabled INTEGER NOT NULL);
                CREATE INDEX items_kind ON items(kind);
                ALTER TABLE totals ADD COLUMN image_bytes INTEGER NOT NULL DEFAULT 0;
            ")?;
            {
                let mut old = tx.prepare("SELECT id,text,size FROM history")?;
                let mut rows = old.query([])?;
                while let Some(row) = rows.next()? {
                    let text: String = row.get(1)?;
                    let (kind, detail) = content::classify(&text);
                    tx.execute(
                        "INSERT INTO items VALUES(?,?,?,?,?)",
                        params![
                            row.get::<_, i64>(0)?,
                            text,
                            row.get::<_, i64>(2)?,
                            kind,
                            detail
                        ],
                    )?;
                }
            }
            tx.execute_batch("
                INSERT INTO activity(id,source,created,recency) SELECT id,source,created,recency FROM latest;
                DROP TABLE latest;
                DROP TABLE history;
                ALTER TABLE items RENAME TO history;
                ALTER TABLE activity RENAME TO latest;
                CREATE TRIGGER added AFTER INSERT ON history BEGIN
                  UPDATE totals SET rows=rows+1, bytes=bytes+NEW.size WHERE id=1; END;
                CREATE TRIGGER removed AFTER DELETE ON history BEGIN
                  UPDATE totals SET rows=rows-1, bytes=bytes-OLD.size WHERE id=1; END;
                CREATE TRIGGER image_added AFTER INSERT ON pictures BEGIN
                  UPDATE totals SET image_bytes=image_bytes+length(NEW.png)+length(NEW.thumbnail) WHERE id=1; END;
                CREATE TRIGGER image_removed AFTER DELETE ON pictures BEGIN
                  UPDATE totals SET image_bytes=image_bytes-length(OLD.png)-length(OLD.thumbnail) WHERE id=1; END;
                PRAGMA user_version=2;
            ")?;
        }
        if version < 3 {
            tx.execute_batch("
              CREATE TABLE settings(id INTEGER PRIMARY KEY, hours INTEGER NOT NULL,image_hours INTEGER NOT NULL,
                  max_entries INTEGER NOT NULL,edge INTEGER NOT NULL,sync_images INTEGER NOT NULL);
              ALTER TABLE pictures ADD COLUMN origin TEXT;
              ALTER TABLE pictures ADD COLUMN ticket TEXT;
              ALTER TABLE pictures ADD COLUMN share TEXT;
              CREATE UNIQUE INDEX picture_share ON pictures(share);
              CREATE INDEX latest_created ON latest(created);
              CREATE TRIGGER image_updated AFTER UPDATE OF png,thumbnail ON pictures BEGIN
                UPDATE totals SET image_bytes=image_bytes+length(NEW.png)+length(NEW.thumbnail)
                  -length(OLD.png)-length(OLD.thumbnail) WHERE id=1; END;
              PRAGMA user_version=3;
            ")?;
        }
        Settings::read(&tx)?.cleanup(&tx, None)?;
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
        self.store(Some(text), None, source, None, remote)
    }
    pub fn local_text(&mut self, text: &str, source: &str, icon: Option<&str>) -> Result<Entry> {
        validate(text)?;
        self.store(Some(text), None, source, icon, None)?
            .ok_or_else(|| anyhow::anyhow!("无法保存文本"))
    }
    pub fn add_image(
        &mut self,
        picture: &Picture,
        source: &str,
        icon: Option<&str>,
    ) -> Result<Entry> {
        self.store(None, Some(picture), source, icon, None)?
            .ok_or_else(|| anyhow::anyhow!("无法保存图片"))
    }
    fn store(
        &mut self,
        text: Option<&str>,
        image: Option<&Picture>,
        source: &str,
        icon: Option<&str>,
        remote: Option<(&str, &str)>,
    ) -> Result<Option<Entry>> {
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
        let settings = Settings::read(&tx)?;
        let mut evicted_ids = settings.cleanup(&tx, None)?;
        let created_at = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
        let recency: i64 = tx.query_row(
            "UPDATE totals SET clock=clock+1 WHERE id=1 RETURNING clock",
            [],
            |r| r.get(0),
        )?;
        let (kind, detail, existing) = if let Some(pic) = image {
            (
                "image",
                pic.dimensions.clone(),
                tx.query_row("SELECT id FROM pictures WHERE hash=?", [&pic.hash], |r| {
                    r.get::<_, i64>(0)
                })
                .optional()?,
            )
        } else {
            let (kind, detail) = content::classify(text.unwrap_or_default());
            (
                kind,
                detail,
                tx.query_row("SELECT id FROM history WHERE text=?", [text], |r| r.get(0))
                    .optional()?,
            )
        };
        let id = existing.unwrap_or(recency);
        if existing.is_none() {
            tx.execute(
                "INSERT INTO history(id,text,size,kind,detail) VALUES(?,?,?,?,?)",
                params![id, text, text.map_or(0, str::len), kind, detail],
            )?;
        }
        let mut remote_id = None;
        let mut thumbnail = None;
        let mut detail = detail;
        if let Some(pic) = image {
            tx.execute("INSERT INTO pictures(id,hash,png,thumbnail,origin,ticket) VALUES(?,?,?,?,?,?)
                ON CONFLICT(id) DO UPDATE SET
                  png=CASE WHEN length(excluded.png)>0 THEN excluded.png ELSE pictures.png END,
                  origin=CASE WHEN length(excluded.png)+length(pictures.png)=0 THEN excluded.origin END,
                  ticket=CASE WHEN length(excluded.png)+length(pictures.png)=0 THEN excluded.ticket END,
                  thumbnail=CASE WHEN length(excluded.png)>0 OR length(pictures.png)=0 THEN excluded.thumbnail ELSE pictures.thumbnail END",
                params![id,pic.hash,pic.png,pic.thumbnail,remote.map(|r|r.0),remote.map(|r|r.1)])?;
            (remote_id, thumbnail) = tx.query_row(
                "SELECT origin,thumbnail FROM pictures WHERE id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if existing.is_some() && remote.is_some() && remote_id.is_none() {
                detail =
                    tx.query_row("SELECT detail FROM history WHERE id=?", [id], |r| r.get(0))?;
            } else if existing.is_some() {
                tx.execute(
                    "UPDATE history SET detail=? WHERE id=?",
                    params![detail, id],
                )?;
            }
        }
        tx.execute(
            "INSERT INTO latest(id,source,created,recency,icon) VALUES(?,?,?,?,?)
             ON CONFLICT(id) DO UPDATE SET source=excluded.source,
               created=excluded.created,recency=excluded.recency,icon=excluded.icon",
            params![id, source, created_at, recency, icon],
        )?;
        let mut pruned_through = None;

        loop {
            let (text_full, images_full, too_many): (bool, bool, bool) = tx.query_row(
                "SELECT bytes>?, image_bytes>?, rows>? FROM totals WHERE id=1",
                params![MAX_BYTES, MAX_IMAGE_BYTES, settings.limit],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            // A large screenshot must not flush older text just to free image space.
            let oldest = if text_full {
                "SELECT id,recency FROM latest JOIN history USING(id) WHERE kind!='image' ORDER BY recency LIMIT 1"
            } else if images_full {
                "SELECT id,recency FROM latest JOIN pictures USING(id) ORDER BY recency LIMIT 1"
            } else if too_many {
                "SELECT id,recency FROM latest ORDER BY recency LIMIT 1"
            } else {
                break;
            };
            let (old_id, old_recency): (i64, i64) =
                tx.query_row(oldest, [], |r| Ok((r.get(0)?, r.get(1)?)))?;
            tx.execute("DELETE FROM history WHERE id=?", [old_id])?;
            if text_full || images_full {
                evicted_ids.push(old_id);
            } else {
                pruned_through = Some(old_recency);
            }
        }
        tx.commit()?;
        Ok(Some(Entry {
            id,
            recency,
            text: text.unwrap_or(&detail).into(),
            icon: icon.map(str::to_owned),
            thumbnail,
            remote: remote_id,
            kind: kind.into(),
            detail,
            source: source.into(),
            created_at,
            pruned_through,
            evicted_ids,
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
        self.filtered(query, "all", before, limit)
    }
    pub fn filtered(
        &self,
        query: &str,
        kind: &str,
        before: Option<i64>,
        limit: u32,
    ) -> Result<Vec<Entry>> {
        self.entries(query, kind, before, limit.min(100), None)
    }
    pub fn cards(&self, query: &str, kind: &str) -> Result<Vec<Entry>> {
        self.card_page(query, kind, 0)
    }
    pub fn card_page(&self, query: &str, kind: &str, offset: u32) -> Result<Vec<Entry>> {
        self.entries(query, kind, None, 20, Some(offset))
    }
    const FILTER: &'static str =
        "(?1='all' OR kind=?1) AND (?2='' OR instr(lower(coalesce(text,detail)),lower(?2))>0)";
    pub fn count(&self, query: &str, kind: &str) -> Result<usize> {
        let sql = format!("SELECT count(*) FROM history WHERE {}", Self::FILTER);
        Ok(self.0.query_row(&sql, params![kind, query], |r| r.get(0))?)
    }
    fn entries(
        &self,
        query: &str,
        kind: &str,
        before: Option<i64>,
        limit: u32,
        offset: Option<u32>,
    ) -> Result<Vec<Entry>> {
        let body = if offset.is_some() {
            "substr(coalesce(text,detail),1,96)"
        } else {
            "coalesce(text,detail)"
        };
        let sql = format!(
            "SELECT id,{body},source,created,recency,kind,detail,thumbnail,icon,origin FROM latest
            JOIN history USING(id) LEFT JOIN pictures USING(id)
            WHERE {} AND recency<?3 ORDER BY recency DESC LIMIT ?4 OFFSET ?5",
            Self::FILTER
        );
        let mut stmt = self.0.prepare_cached(&sql)?;
        let rows = stmt.query_map(
            params![
                kind,
                query,
                before.unwrap_or(i64::MAX),
                limit,
                offset.unwrap_or_default()
            ],
            Entry::read,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn previews(&self, query: &str) -> Result<Vec<(i64, String)>> {
        Ok(self
            .cards(query, "all")?
            .into_iter()
            .map(|e| (e.id, e.text))
            .collect())
    }
    pub fn picture(&self, id: i64) -> Result<Option<Picture>> {
        Ok(self
            .0
            .query_row(
                "SELECT png,hash,thumbnail,detail FROM pictures JOIN history USING(id) JOIN latest USING(id) WHERE id=? AND length(png)>0 AND created>?",
                params![id,self.settings()?.image_cutoff()?],
                |r| {
                    Ok(Picture {
                        png: r.get(0)?,
                        hash: r.get(1)?,
                        thumbnail: r.get(2)?,
                        dimensions: r.get(3)?,
                    })
                },
            )
            .optional()?)
    }
    pub fn capture_images(&self) -> Result<bool> {
        Ok(self
            .0
            .query_row(
                "SELECT enabled FROM preferences WHERE name='capture_images'",
                [],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(true))
    }
    pub fn set_capture_images(&mut self, value: bool) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO preferences VALUES('capture_images',?)",
            [value],
        )?;
        Ok(())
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
