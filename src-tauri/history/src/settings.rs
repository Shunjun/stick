use super::*;
use anyhow::ensure;
use serde::Deserialize;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug, Default)]
#[serde(rename_all = "lowercase")]
#[repr(i32)]
pub enum Edge {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub hours: u32,
    pub image_hours: u32,
    pub limit: usize,
    pub edge: Edge,
    pub sync_images: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hours: 0,
            image_hours: 24,
            limit: MAX_ROWS,
            edge: Edge::Bottom,
            sync_images: true,
        }
    }
}

impl Settings {
    fn validate(self) -> Result<()> {
        ensure!(
            (1..=10_000).contains(&self.limit)
                && self.hours <= 8760
                && (1..=8760).contains(&self.image_hours),
            "历史保留设置超出范围"
        );
        Ok(())
    }
    pub(super) fn read(db: &Connection) -> Result<Self> {
        let settings = db
            .query_row(
                "SELECT hours,image_hours,max_entries,edge,sync_images FROM settings WHERE id=1",
                [],
                |r| {
                    Ok(Self {
                        hours: r.get(0)?,
                        image_hours: r.get(1)?,
                        limit: r.get(2)?,
                        edge: match r.get::<_, i32>(3)? {
                            1 => Edge::Top,
                            2 => Edge::Left,
                            3 => Edge::Right,
                            _ => Edge::Bottom,
                        },
                        sync_images: r.get(4)?,
                    })
                },
            )
            .optional()?
            .unwrap_or_default();
        settings.validate()?;
        Ok(settings)
    }
    fn cutoffs(self) -> Result<(i64, i64)> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64;
        let all = if self.hours == 0 {
            i64::MIN
        } else {
            now - i64::from(self.hours) * 3600000
        };
        Ok((all, all.max(now - i64::from(self.image_hours) * 3600000)))
    }
    pub(super) fn image_cutoff(self) -> Result<i64> {
        Ok(self.cutoffs()?.1)
    }

    fn victims(self, db: &Connection, apply_limit: bool) -> Result<Vec<i64>> {
        self.validate()?;
        let (all, images) = self.cutoffs()?;
        // Apply the count to surviving entries only. A recent but expired
        // screenshot must not consume a slot and evict older text.
        let mut q = db.prepare_cached(
            "SELECT id FROM latest JOIN history USING(id)
           WHERE created<=?1 OR (kind='image' AND created<=?2)",
        )?;
        let mut ids = q
            .query_map([all, images], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<i64>>>()?;
        if apply_limit {
            let mut q = db.prepare_cached(
                "SELECT id FROM latest JOIN history USING(id)
              WHERE created>?1 AND (kind!='image' OR created>?2)
              ORDER BY recency DESC LIMIT -1 OFFSET ?3",
            )?;
            ids.extend(
                q.query_map(params![all, images, self.limit], |r| r.get(0))?
                    .collect::<rusqlite::Result<Vec<i64>>>()?,
            );
        }
        Ok(ids)
    }
    pub(super) fn cleanup(self, db: &Connection, confirmed: Option<usize>) -> Result<Vec<i64>> {
        let ids = self.victims(db, confirmed.is_some())?;
        if let Some(n) = confirmed {
            ensure!(ids.len() == n, "记录数量已变化，请重新保存以确认清理条数");
        }
        let mut delete = db.prepare_cached("DELETE FROM history WHERE id=?")?;
        for id in &ids {
            delete.execute([id])?;
        }
        Ok(ids)
    }
}

impl History {
    pub fn settings(&self) -> Result<Settings> {
        Settings::read(&self.0)
    }
    pub fn preview_retention(&self, settings: Settings) -> Result<usize> {
        Ok(settings.victims(&self.0, true)?.len())
    }
    pub fn save_settings(&mut self, settings: Settings, confirmed: usize) -> Result<Vec<i64>> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ids = settings.cleanup(&tx, Some(confirmed))?;
        tx.execute(
            "INSERT OR REPLACE INTO settings VALUES(1,?,?,?,?,?)",
            params![
                settings.hours,
                settings.image_hours,
                settings.limit,
                settings.edge as i32,
                settings.sync_images
            ],
        )?;
        if !settings.sync_images {
            tx.execute("UPDATE pictures SET share=NULL WHERE share IS NOT NULL", [])?;
        }
        tx.commit()?;
        Ok(ids)
    }
    pub fn expire(&mut self) -> Result<Vec<i64>> {
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let ids = Settings::read(&tx)?.cleanup(&tx, None)?;
        tx.commit()?;
        Ok(ids)
    }
}
