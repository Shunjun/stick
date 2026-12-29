use super::*;
use anyhow::{anyhow, ensure};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{ImageFormat, ImageReader};
use sha2::{Digest, Sha256};
use std::io::Cursor;

fn dimensions(bytes: &[u8]) -> Result<(u32, u32)> {
    let (w, h) =
        ImageReader::with_format(Cursor::new(bytes), ImageFormat::Png).into_dimensions()?;
    ensure!(
        (1..=MAX_PIXELS).contains(&(w as u64 * h as u64)),
        "图片尺寸无效"
    );
    Ok((w, h))
}

impl Picture {
    pub fn bytes(&self) -> &[u8] {
        &self.png
    }
    // SHA-256, original dimensions in network byte order, then a bounded PNG preview.
    pub fn offer(&self) -> Result<Vec<u8>> {
        let (w, h) = dimensions(&self.png)?;
        let mut data = self.hash.clone();
        data.extend(w.to_be_bytes());
        data.extend(h.to_be_bytes());
        // Local thumbnails may be identical to small originals. Never ship
        // that full-resolution PNG as part of the announcement.
        if w <= 256 && h <= 144 {
            let pixels = self.pixels()?;
            let mut preview = image::imageops::thumbnail(&pixels, (w / 2).max(1), (h / 2).max(1));
            if w == 1 && h == 1 {
                preview.as_mut().copy_from_slice(&[0, 0, 0, 0]);
            }
            data.extend(super::content::png(
                preview.width(),
                preview.height(),
                preview.as_raw(),
            )?);
        } else {
            data.extend(STANDARD.decode(&self.thumbnail)?);
        }
        Ok(data)
    }
    pub fn from_offer(data: &[u8]) -> Result<Self> {
        ensure!((41..=192 * 1024).contains(&data.len()), "图片预览大小无效");
        let w = u32::from_be_bytes(data[32..36].try_into()?);
        let h = u32::from_be_bytes(data[36..40].try_into()?);
        ensure!(
            (1..=MAX_PIXELS).contains(&(w as u64 * h as u64)),
            "图片尺寸无效"
        );
        let (tw, th) = dimensions(&data[40..])?;
        ensure!(tw <= 256 && th <= 144, "图片预览尺寸无效");
        let pixels =
            image::load_from_memory_with_format(&data[40..], ImageFormat::Png)?.into_rgba8();
        let thumb = Self::encode(tw, th, pixels.as_raw())?;
        Ok(Self {
            png: Vec::new(),
            hash: data[..32].to_vec(),
            thumbnail: thumb.thumbnail,
            dimensions: format!("{w} × {h}"),
        })
    }
}

impl History {
    pub fn remote_image(
        &mut self,
        preview: &Picture,
        name: &str,
        peer: &str,
        key: &str,
    ) -> Result<Option<Entry>> {
        ensure!(preview.png.is_empty(), "预览格式无效");
        self.store(None, Some(preview), name, None, Some((peer, key)))
    }
    pub fn share(&mut self, id: i64, key: &str) -> Result<()> {
        ensure!(self.settings()?.sync_images, "图片同步已关闭");
        ensure!(
            self.0.execute(
                "UPDATE pictures SET share=? WHERE id=? AND length(png)>0",
                params![key, id]
            )? == 1,
            "图片不存在"
        );
        Ok(())
    }
    pub fn shared_png(&self, key: &str) -> Result<Option<Vec<u8>>> {
        let s = self.settings()?;
        if !s.sync_images {
            return Ok(None);
        }
        Ok(self
            .0
            .query_row(
                "SELECT png FROM pictures JOIN latest USING(id) WHERE share=? AND created>?",
                params![key, s.image_cutoff()?],
                |r| r.get(0),
            )
            .optional()?)
    }
    pub fn image_source(&self, id: i64) -> Result<Option<(String, String)>> {
        let s = self.settings()?;
        Ok(self.0.query_row("SELECT origin,ticket FROM pictures JOIN latest USING(id) WHERE id=? AND origin IS NOT NULL AND created>?", params![id,s.image_cutoff()?],|r|Ok((r.get(0)?,r.get(1)?))).optional()?)
    }
    // Keep the original recency. A cache fill never extends this entry's lifetime.
    pub fn cache_image(&mut self, id: i64, png: &[u8]) -> Result<Vec<i64>> {
        ensure!(png.len() <= MAX_IMAGE, "图片过大");
        let s = self.settings()?;
        ensure!(s.sync_images, "图片同步已关闭");
        let hash = Sha256::digest(png);
        let (w, h) = dimensions(png)?;
        let tx = self
            .0
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let found=tx.query_row("SELECT detail FROM pictures JOIN latest USING(id) JOIN history USING(id) WHERE id=? AND hash=? AND created>?", params![id,&hash[..],s.image_cutoff()?],|r|r.get::<_,String>(0)).optional()?;
        ensure!(
            found.ok_or_else(|| anyhow!("图片已失效或校验失败"))? == format!("{w} × {h}"),
            "原图尺寸不匹配"
        );
        tx.execute(
            "UPDATE pictures SET png=?,origin=NULL,ticket=NULL WHERE id=?",
            params![png, id],
        )?;
        let mut evicted = Vec::new();
        while tx.query_row(
            "SELECT image_bytes>? FROM totals WHERE id=1",
            [MAX_IMAGE_BYTES],
            |r| r.get::<_, bool>(0),
        )? {
            let old:i64=tx.query_row("SELECT id FROM latest JOIN pictures USING(id) WHERE id!=? ORDER BY recency LIMIT 1",[id],|r|r.get(0))?;
            tx.execute("DELETE FROM history WHERE id=?", [old])?;
            evicted.push(old);
        }
        tx.commit()?;
        Ok(evicted)
    }
}
