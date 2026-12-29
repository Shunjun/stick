// Image data stays on the existing authenticated connection. Requests and
// transfers are scoped to one link, so a reconnect cannot complete an old pull.
use super::*;
use tokio::sync::oneshot;

// Older peers ignore unsolicited ACKs. Reserve one non-event ID to negotiate
// support without sending an unknown frame and breaking their text sessions.
pub(super) const CAP: &str = "stick:cap:image-pull:1";
pub(super) const OFFER: u8 = 3;
pub(super) const REQUEST: u8 = 4;
const PART: u8 = 5;
const LAST: u8 = 6;
const MISSING: u8 = 7;
const CHUNK: usize = 128 * 1024;
const LIMIT: usize = 8 * 1024 * 1024;
const PREVIEW: usize = 192 * 1024;

pub struct ImageReply {
    id: String,
    tx: mpsc::Sender<Arc<Vec<u8>>>,
}
impl ImageReply {
    pub async fn send(self, png: Option<&[u8]>) -> Result<()> {
        timeout(DEADLINE, async {
            let Some(bytes) = png.filter(|b| !b.is_empty() && b.len() <= LIMIT) else {
                self.tx
                    .send(Arc::new(packet(MISSING, &self.id, &[])))
                    .await?;
                return Ok::<_, anyhow::Error>(());
            };
            let chunks = bytes.chunks(CHUNK);
            let count = chunks.len();
            for (i, data) in chunks.enumerate() {
                self.tx
                    .send(Arc::new(packet(
                        if i + 1 == count { LAST } else { PART },
                        &self.id,
                        data,
                    )))
                    .await?;
            }
            Ok(())
        })
        .await?
    }
}

pub(super) struct Download {
    bytes: Vec<u8>,
    done: oneshot::Sender<Option<Vec<u8>>>,
}
impl Node {
    #[cfg(test)]
    pub(super) fn image_peers(&self) -> usize {
        self.0
            .state
            .lock()
            .links
            .values()
            .filter(|l| l.images)
            .count()
    }
    pub fn offer_image(&self, key: &str, preview: &[u8]) -> Result<()> {
        ensure!(
            valid_id(key) && !preview.is_empty() && preview.len() <= PREVIEW,
            "invalid image preview"
        );
        let frame = Arc::new(packet(OFFER, key, preview));
        for link in self.0.state.lock().links.values().filter(|l| l.images) {
            if link.tx.try_send(frame.clone()).is_err() {
                link.stop.cancel();
            }
        }
        Ok(())
    }
    pub async fn pull_image(&self, source: &str, key: &str) -> Result<Vec<u8>> {
        ensure!(valid_id(key), "图片标识无效");
        let request = B64.encode(random()?);
        let (done, rx) = oneshot::channel();
        {
            let mut state = self.0.state.lock();
            let link = state
                .links
                .get_mut(source)
                .filter(|l| !l.stop.is_cancelled())
                .ok_or_else(|| anyhow!("源设备已离线"))?;
            link.downloads.retain(|_, d| !d.done.is_closed());
            ensure!(link.downloads.len() < 2, "正在下载其他图片，请稍后重试");
            link.tx
                .try_send(Arc::new(packet(REQUEST, &request, key.as_bytes())))
                .map_err(|_| anyhow!("源设备繁忙"))?;
            link.downloads.insert(
                request.clone(),
                Download {
                    bytes: vec![],
                    done,
                },
            );
        }
        let result = timeout(DEADLINE, rx).await;
        if let Some(link) = self.0.state.lock().links.get_mut(source) {
            link.downloads.remove(&request);
        }
        result
            .map_err(|_| anyhow!("图片下载超时"))?
            .map_err(|_| anyhow!("源设备已离线"))?
            .ok_or_else(|| anyhow!("原图已清理或暂时不可用"))
    }
}
impl Link {
    pub(super) fn image_frame(&mut self, kind: u8, id: &str, data: &[u8]) -> Result<Option<Event>> {
        match kind {
            OFFER => {
                ensure!(
                    self.images && !data.is_empty() && data.len() <= PREVIEW,
                    "invalid offer"
                );
                Ok(Some(Event::ImageOffered {
                    peer: self.peer.clone(),
                    key: id.into(),
                    preview: data.to_vec(),
                }))
            }
            REQUEST => {
                let key = std::str::from_utf8(data)?;
                ensure!(self.images && valid_id(key), "invalid image request");
                Ok(Some(Event::ImageRequested {
                    key: key.into(),
                    reply: ImageReply {
                        id: id.into(),
                        tx: self.tx.clone(),
                    },
                }))
            }
            PART | LAST | MISSING => {
                let Some(pull) = self.downloads.get_mut(id) else {
                    return Ok(None);
                };
                match kind {
                    PART => ensure!(data.len() == CHUNK, "invalid chunk"),
                    LAST => ensure!(
                        !data.is_empty() && data.len() <= CHUNK,
                        "invalid last chunk"
                    ),
                    _ => ensure!(data.is_empty(), "invalid missing response"),
                }
                ensure!(pull.bytes.len() + data.len() <= LIMIT, "image too large");
                pull.bytes.extend_from_slice(data);
                if kind != PART {
                    if let Some(pull) = self.downloads.remove(id) {
                        let _ = pull.done.send((kind == LAST).then_some(pull.bytes));
                    }
                }
                Ok(None)
            }
            _ => bail!("unknown frame"),
        }
    }
}
