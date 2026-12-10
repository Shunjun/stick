use anyhow::{ensure, Result};
use parking_lot::Mutex;
use snow::{Builder, TransportState};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

pub type Cipher = Arc<Mutex<TransportState>>;
const PATTERN: &str = "Noise_XXpsk3_25519_ChaChaPoly_SHA256";
const CHUNK: usize = 16384;
pub const MAX: usize = 256 * 1024 + 128;

pub fn keypair() -> Result<snow::Keypair> {
    Ok(Builder::new(PATTERN.parse()?).generate_keypair()?)
}
async fn read_record(r: &mut (impl AsyncRead + Unpin), limit: usize) -> Result<Vec<u8>> {
    let len = r.read_u16().await? as usize;
    ensure!(len > 0 && len <= limit, "invalid record size");
    let mut data = vec![0; len];
    r.read_exact(&mut data).await?;
    Ok(data)
}
async fn write_record(w: &mut (impl AsyncWrite + Unpin), data: &[u8]) -> Result<()> {
    w.write_u16(data.len().try_into()?).await?;
    w.write_all(data).await?;
    Ok(())
}
pub async fn handshake(
    s: &mut TcpStream,
    client: bool,
    mode: u8,
    key: &[u8],
    psk: &[u8; 32],
) -> Result<(Cipher, Vec<u8>)> {
    let prologue = [b'S', b'T', 1, mode];
    let b = Builder::new(PATTERN.parse()?)
        .prologue(&prologue)?
        .local_private_key(key)?
        .psk(3, psk)?;
    let mut h = if client {
        b.build_initiator()?
    } else {
        b.build_responder()?
    };
    let mut buf = [0; 256];
    for step in 0..3 {
        if (step % 2 == 0) == client {
            let n = h.write_message(&[], &mut buf)?;
            write_record(s, &buf[..n]).await?;
        } else {
            let data = read_record(s, 256).await?;
            ensure!(
                h.read_message(&data, &mut buf)? == 0,
                "invalid handshake payload"
            );
        }
    }
    let remote = h.get_remote_static().unwrap().to_vec();
    Ok((Arc::new(Mutex::new(h.into_transport_mode()?)), remote))
}

// Each encrypted record contains the remaining message length followed by one chunk.
pub async fn send(w: &mut (impl AsyncWrite + Unpin), c: &Cipher, mut data: &[u8]) -> Result<()> {
    ensure!(
        !data.is_empty() && data.len() <= MAX,
        "invalid message size"
    );
    while !data.is_empty() {
        let n = data.len().min(CHUNK);
        let mut plain = Vec::with_capacity(n + 4);
        plain.extend_from_slice(&(data.len() as u32).to_be_bytes());
        plain.extend_from_slice(&data[..n]);
        let mut out = vec![0; plain.len() + 16];
        c.lock().write_message(&plain, &mut out)?;
        write_record(w, &out).await?;
        data = &data[n..];
    }
    Ok(())
}
pub async fn recv(r: &mut (impl AsyncRead + Unpin), c: &Cipher, limit: usize) -> Result<Vec<u8>> {
    let first = r.read_u8().await?;
    tokio::time::timeout(super::DEADLINE, async {
        let mut first = Some(first);
        let mut out = Vec::new();
        let mut expected = None;
        loop {
            let record = if let Some(high) = first.take() {
                let len = u16::from_be_bytes([high, r.read_u8().await?]) as usize;
                ensure!(len > 0 && len <= CHUNK + 20, "invalid record length");
                let mut bytes = vec![0; len];
                r.read_exact(&mut bytes).await?;
                bytes
            } else {
                read_record(r, CHUNK + 20).await?
            };
            let mut plain = vec![0; record.len()];
            let n = c.lock().read_message(&record, &mut plain)?;
            ensure!(n > 4, "empty record");
            let remaining = u32::from_be_bytes(plain[..4].try_into()?) as usize;
            ensure!(
                remaining <= limit
                    && expected.unwrap_or(remaining) == remaining
                    && n - 4 == remaining.min(CHUNK),
                "invalid chunk"
            );
            out.extend_from_slice(&plain[4..n]);
            if remaining == n - 4 {
                return Ok(out);
            }
            expected = Some(remaining - (n - 4));
        }
    })
    .await?
}
