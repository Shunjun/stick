#![doc = include_str!("../README.md")]
#[cfg(target_os = "ios")]
mod bonjour;
#[cfg(not(target_os = "ios"))]
mod discovery;
mod images;
mod wire;
use anyhow::{anyhow, bail, ensure, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
pub use images::ImageReply;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io::Write,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{mpsc, Semaphore},
    time::timeout,
};
use tokio_util::sync::CancellationToken;
pub const INVITE_PREFIX: &str = "stick-invite:v1:";
pub const MAX_TEXT: usize = 256 * 1024;
const DEADLINE: Duration = Duration::from_secs(8);
const MAX_PEERS: usize = 16;

#[derive(Clone, Debug)]
pub struct Peer {
    pub id: String,
    pub name: String,
}
pub enum Event {
    ImageOffered {
        peer: Peer,
        key: String,
        preview: Vec<u8>,
    },
    ImageRequested {
        key: String,
        reply: ImageReply,
    },
    PeersChanged,
    Received {
        peer: Peer,
        event_id: String,
        text: String,
        receipt: Receipt,
    },
    Delivered {
        peer_id: String,
        event_id: String,
    },
}
pub struct Receipt {
    id: String,
    tx: mpsc::Sender<Arc<Vec<u8>>>,
    stop: CancellationToken,
}
impl Receipt {
    pub fn ack(self) {
        if self
            .tx
            .try_send(Arc::new(packet(2, &self.id, &[])))
            .is_err()
        {
            self.stop.cancel();
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Identity {
    private: [u8; 32],
    public: [u8; 32],
    group: Option<[u8; 32]>,
}
fn save(path: &Path, id: &Identity) -> Result<()> {
    let parent = path.parent().ok_or(anyhow!("invalid identity path"))?;
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(&serde_json::to_vec(id)?)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    #[cfg(unix)]
    std::fs::File::open(parent)?.sync_all()?;
    Ok(())
}
fn random() -> Result<[u8; 32]> {
    let mut bytes = [0; 32];
    getrandom::getrandom(&mut bytes).map_err(|_| anyhow!("random generator unavailable"))?;
    Ok(bytes)
}
fn validate_name(name: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty() && name.len() <= 128 && !name.chars().any(char::is_control),
        "invalid device name"
    );
    Ok(())
}
fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_graphic())
}
fn packet(kind: u8, id: &str, data: &[u8]) -> Vec<u8> {
    let mut p = Vec::with_capacity(2 + id.len() + data.len());
    p.extend([kind, id.len() as u8]);
    p.extend(id.as_bytes());
    p.extend(data);
    p
}
#[derive(Serialize, Deserialize)]
struct Invite {
    issuer: [u8; 32],
    secret: [u8; 32],
    addresses: Vec<SocketAddr>,
}
impl Invite {
    fn encode(&self) -> Result<String> {
        Ok(format!(
            "{INVITE_PREFIX}{}",
            B64.encode(serde_json::to_vec(self)?)
        ))
    }
    fn decode(token: &str) -> Result<Self> {
        ensure!(token.len() <= 4096, "invite too long");
        let payload = token
            .strip_prefix(INVITE_PREFIX)
            .ok_or(anyhow!("unsupported invite format"))?;
        let invite: Self = serde_json::from_slice(&B64.decode(payload)?)?;
        ensure!(
            !invite.addresses.is_empty() && invite.addresses.len() <= 8,
            "invalid endpoints"
        );
        Ok(invite)
    }
}
struct Link {
    peer: Peer,
    preferred: bool,
    stop: CancellationToken,
    tx: mpsc::Sender<Arc<Vec<u8>>>,
    pending: HashSet<String>,
    images: bool,
    downloads: HashMap<String, images::Download>,
    generation: u64,
}
struct State {
    identity: Identity,
    invite: Option<([u8; 32], Instant)>,
    links: HashMap<String, Link>,
    generation: u64,
}
struct Inner {
    enrollment: tokio::sync::Mutex<()>,
    path: PathBuf,
    name: String,
    port: u16,
    state: Mutex<State>,
    events: mpsc::Sender<Event>,
    stop: CancellationToken,
    slots: Arc<Semaphore>,
    #[cfg(not(target_os = "ios"))]
    discovery: Option<mdns_sd::ServiceDaemon>,
    #[cfg(target_os = "ios")]
    discovery: bool,
    change: tokio::sync::watch::Sender<u64>,
}
#[derive(Clone)]
pub struct Node(Arc<Inner>);
impl Node {
    pub async fn start(
        identity_path: PathBuf,
        device_name: String,
    ) -> Result<(Self, mpsc::Receiver<Event>)> {
        Self::open(identity_path, device_name, true).await
    }
    async fn open(
        path: PathBuf,
        name: String,
        discover: bool,
    ) -> Result<(Self, mpsc::Receiver<Event>)> {
        validate_name(&name)?;
        let identity = match std::fs::read(&path) {
            Ok(data) => serde_json::from_slice(&data)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let keys = wire::keypair()?;
                let id = Identity {
                    private: keys.private.as_slice().try_into()?,
                    public: keys.public.as_slice().try_into()?,
                    group: None,
                };
                save(&path, &id)?;
                id
            }
            Err(e) => return Err(e.into()),
        };
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).await?;
        let (events, rx) = mpsc::channel(32);
        let node = Self(Arc::new(Inner {
            enrollment: tokio::sync::Mutex::new(()),
            port: listener.local_addr()?.port(),
            path,
            name,
            state: Mutex::new(State {
                identity,
                invite: None,
                links: HashMap::new(),
                generation: 0,
            }),
            stop: CancellationToken::new(),
            slots: Arc::new(Semaphore::new(16)),
            events,
            #[cfg(target_os = "ios")]
            discovery: discover,
            #[cfg(not(target_os = "ios"))]
            discovery: if discover {
                Some(mdns_sd::ServiceDaemon::new()?)
            } else {
                None
            },
            change: tokio::sync::watch::channel(0).0,
        }));
        node.discover()?;
        let mut updates = node.0.change.subscribe();
        let event_tx = node.0.events.clone();
        let ended = node.0.stop.clone();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = ended.cancelled() => break,
                    update = updates.changed() => if update.is_err() { break },
                }
                tokio::select! {
                    _ = ended.cancelled() => break,
                    sent = event_tx.send(Event::PeersChanged) => if sent.is_err() { break },
                }
            }
        });
        let n = node.clone();
        tokio::spawn(async move {
            loop {
                let accepted = tokio::select! {
                    _ = n.0.stop.cancelled() => break,
                    result = listener.accept() => result,
                };
                let Ok((stream, _)) = accepted else { break };
                let Ok(permit) = n.0.slots.clone().try_acquire_owned() else {
                    continue;
                };
                let node = n.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    tokio::select! {
                        _ = node.0.stop.cancelled() => (),
                        _ = timeout(DEADLINE, node.incoming(stream)) => (),
                    }
                });
            }
        });
        Ok((node, rx))
    }
    pub fn group_id(&self) -> Option<String> {
        self.0
            .state
            .lock()
            .identity
            .group
            .map(|key| B64.encode(&Sha256::digest(key)[..16]))
    }
    pub fn peers(&self) -> Vec<Peer> {
        self.0
            .state
            .lock()
            .links
            .values()
            .map(|l| l.peer.clone())
            .collect()
    }
    pub fn shutdown(&self) {
        self.0.stop.cancel();
        #[cfg(not(target_os = "ios"))]
        if let Some(d) = &self.0.discovery {
            let _ = d.shutdown();
        }
    }
    fn install(&self, group: [u8; 32]) -> Result<()> {
        {
            let mut state = self.0.state.lock();
            ensure!(state.identity.group.is_none(), "already enrolled");
            let mut identity = state.identity.clone();
            identity.group = Some(group);
            save(&self.0.path, &identity)?;
            state.identity = identity;
        }
        self.discover()?;
        self.changed();
        Ok(())
    }
    fn changed(&self) {
        self.0.change.send_modify(|v| *v = v.wrapping_add(1));
    }
    pub async fn create_invite(&self) -> Result<String> {
        let _enrollment = self
            .0
            .enrollment
            .try_lock()
            .map_err(|_| anyhow!("enrollment busy"))?;
        ensure!(!self.0.stop.is_cancelled(), "node stopped");
        if self.group_id().is_none() {
            self.install(random()?)?;
        }
        let mut addresses: Vec<_> = if_addrs::get_if_addrs()?
            .into_iter()
            .filter_map(|i| match i.ip() {
                std::net::IpAddr::V4(ip) if !ip.is_loopback() => {
                    Some(SocketAddr::from((ip, self.0.port)))
                }
                _ => None,
            })
            .take(7)
            .collect();
        addresses.push((Ipv4Addr::LOCALHOST, self.0.port).into());
        let secret = random()?;
        let mut state = self.0.state.lock();
        state.invite = Some((secret, Instant::now() + Duration::from_secs(120)));
        Invite {
            issuer: state.identity.public,
            secret,
            addresses,
        }
        .encode()
    }
    pub async fn join_group(&self, token: &str) -> Result<()> {
        let _enrollment = self
            .0
            .enrollment
            .try_lock()
            .map_err(|_| anyhow!("enrollment busy"))?;
        ensure!(!self.0.stop.is_cancelled(), "node stopped");
        ensure!(self.group_id().is_none(), "device already enrolled");
        let invite = Invite::decode(token)?;
        let private = self.0.state.lock().identity.private;
        for addr in invite.addresses {
            let result = timeout(DEADLINE, async {
                let mut s = TcpStream::connect(addr).await?;
                s.write_u8(1).await?;
                let (c, remote) =
                    wire::handshake(&mut s, true, 1, &private, &invite.secret).await?;
                ensure!(remote == invite.issuer, "issuer mismatch");
                wire::send(&mut s, &c, self.0.name.as_bytes()).await?;
                let response = wire::recv(&mut s, &c, 160).await?;
                ensure!(response.len() > 32, "invalid enrollment response");
                let group = response[..32].try_into()?;
                let name = std::str::from_utf8(&response[32..])?.to_owned();
                validate_name(&name)?;
                self.install(group)?;
                self.attach(s, c, remote, name, true)?;
                Ok::<(), anyhow::Error>(())
            })
            .await;
            if let Ok(Ok(())) = result {
                return Ok(());
            }
            if self.group_id().is_some() {
                bail!("group saved but session setup failed");
            }
        }
        bail!("invite unavailable, expired or already used")
    }
    async fn incoming(&self, mut s: TcpStream) -> Result<()> {
        let mode = s.read_u8().await?;
        let (key, secret) = {
            let st = self.0.state.lock();
            let psk = match mode {
                0 => st.identity.group,
                1 => st
                    .invite
                    .filter(|(_, end)| *end > Instant::now())
                    .map(|p| p.0),
                _ => None,
            };
            (st.identity.private, psk.ok_or(anyhow!("unauthorized"))?)
        };
        let (c, remote) = wire::handshake(&mut s, false, mode, &key, &secret).await?;
        let name = String::from_utf8(wire::recv(&mut s, &c, 128).await?)?;
        validate_name(&name)?;
        let mut response = Vec::new();
        if mode == 1 {
            let mut st = self.0.state.lock();
            ensure!(
                st.invite
                    .is_some_and(|(k, end)| k == secret && end > Instant::now()),
                "invite spent"
            );
            st.invite = None;
            response.extend(st.identity.group.ok_or(anyhow!("no group"))?);
        }
        response.extend(self.0.name.as_bytes());
        wire::send(&mut s, &c, &response).await?;
        self.attach(s, c, remote, name, false)
    }
    async fn connect(&self, addr: SocketAddr, expected: &str) -> Result<()> {
        let identity = self.0.state.lock().identity.clone();
        let group = identity.group.ok_or(anyhow!("no group"))?;
        let mut s = TcpStream::connect(addr).await?;
        s.write_u8(0).await?;
        let (c, remote) = wire::handshake(&mut s, true, 0, &identity.private, &group).await?;
        ensure!(B64.encode(&remote) == expected, "peer identity mismatch");
        wire::send(&mut s, &c, self.0.name.as_bytes()).await?;
        let name = String::from_utf8(wire::recv(&mut s, &c, 128).await?)?;
        validate_name(&name)?;
        self.attach(s, c, remote, name, true)
    }
    pub fn send_text(&self, event_id: String, text: String) -> Result<Vec<String>> {
        ensure!(!self.0.stop.is_cancelled(), "node stopped");
        ensure!(
            valid_id(&event_id) && event_id != images::CAP && text.len() <= MAX_TEXT,
            "invalid event id or oversized text"
        );
        let frame = Arc::new(packet(1, &event_id, text.as_bytes()));
        let mut state = self.0.state.lock();
        ensure!(
            state.links.values().all(|l| !l.pending.contains(&event_id)),
            "event already in flight"
        );
        let mut targets = Vec::new();
        for (id, link) in &mut state.links {
            targets.push(id.clone());
            if link.pending.len() >= 32 || link.tx.try_send(frame.clone()).is_err() {
                link.stop.cancel();
            } else {
                link.pending.insert(event_id.clone());
            }
        }
        Ok(targets)
    }
    fn attach(
        &self,
        s: TcpStream,
        c: wire::Cipher,
        remote: Vec<u8>,
        name: String,
        client: bool,
    ) -> Result<()> {
        configure_session_socket(&s)?;
        let peer = Peer {
            id: B64.encode(&remote),
            name,
        };
        let stop = self.0.stop.child_token();
        let (tx, mut rx) = mpsc::channel(8);
        let generation = {
            let mut state = self.0.state.lock();
            ensure!(
                remote != state.identity.public && !self.0.stop.is_cancelled(),
                "self connection or stopped"
            );
            let preferred = (state.identity.public.as_slice() < remote.as_slice()) == client;
            if let Some(old) = state.links.get(&peer.id) {
                if !preferred || old.preferred {
                    return Ok(());
                }
                old.stop.cancel();
            } else {
                ensure!(state.links.len() < MAX_PEERS, "peer limit");
            }
            state.generation += 1;
            let generation = state.generation;
            state.links.insert(
                peer.id.clone(),
                Link {
                    peer: peer.clone(),
                    preferred,
                    generation,
                    stop: stop.clone(),
                    tx: tx.clone(),
                    pending: HashSet::new(),
                    images: false,
                    downloads: HashMap::new(),
                },
            );
            generation
        };
        self.changed();
        let n = self.clone();
        tokio::spawn(async move {
            let (mut r, mut w) = s.into_split();
            let writer = async {
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                timeout(
                    DEADLINE,
                    wire::send(&mut w, &c, &packet(2, images::CAP, &[])),
                )
                .await??;
                while let Some(data) = rx.recv().await {
                    timeout(DEADLINE, wire::send(&mut w, &c, &data)).await??;
                }
                Ok::<_, anyhow::Error>(())
            };
            let reader = async {
                loop {
                    let p = wire::recv(&mut r, &c, wire::MAX).await?;
                    ensure!(p.len() >= 2, "short frame");
                    let end = 2 + p[1] as usize;
                    ensure!(end <= p.len(), "invalid id length");
                    let id = std::str::from_utf8(&p[2..end])?;
                    ensure!(valid_id(id), "invalid id");
                    let event = match p[0] {
                        1 => {
                            ensure!(p.len() - end <= MAX_TEXT, "text too large");
                            Event::Received {
                                peer: peer.clone(),
                                event_id: id.to_owned(),
                                text: std::str::from_utf8(&p[end..])?.to_owned(),
                                receipt: Receipt {
                                    id: id.to_owned(),
                                    tx: tx.clone(),
                                    stop: stop.clone(),
                                },
                            }
                        }
                        2 => {
                            ensure!(p.len() == end, "invalid ACK");
                            let mut st = n.0.state.lock();
                            let Some(link) = st.links.get_mut(&peer.id) else {
                                break;
                            };
                            if link.generation != generation {
                                break;
                            }
                            if id == images::CAP {
                                link.images =
                                    cfg!(not(any(target_os = "android", target_os = "ios")));
                                continue;
                            }
                            if !link.pending.remove(id) {
                                continue;
                            }
                            Event::Delivered {
                                peer_id: peer.id.clone(),
                                event_id: id.to_owned(),
                            }
                        }
                        kind => {
                            let mut st = n.0.state.lock();
                            let Some(link) = st
                                .links
                                .get_mut(&peer.id)
                                .filter(|l| l.generation == generation)
                            else {
                                break;
                            };
                            let Some(event) = link.image_frame(kind, id, &p[end..])? else {
                                continue;
                            };
                            event
                        }
                    };
                    n.0.events
                        .try_send(event)
                        .map_err(|_| anyhow!("event queue full"))?;
                }
                Ok::<_, anyhow::Error>(())
            };
            tokio::select! {_=stop.cancelled()=>(),_=reader=>(),_=writer=>()}
            stop.cancel();
            let mut st = n.0.state.lock();
            if st
                .links
                .get(&peer.id)
                .is_some_and(|l| l.generation == generation)
            {
                st.links.remove(&peer.id);
                drop(st);
                n.changed();
            }
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests;

impl Node {
    async fn reconnect(&self, id: String, addrs: Vec<SocketAddr>) {
        let mut changed = self.0.change.subscribe();
        let mut delay = 1;
        loop {
            changed.borrow_and_update();
            if self.0.state.lock().links.contains_key(&id) {
                delay = 1;
                if changed.changed().await.is_err() {
                    break;
                }
                continue;
            }
            for addr in &addrs {
                if let Ok(Ok(())) = timeout(DEADLINE, self.connect(*addr, &id)).await {
                    break;
                }
            }
            tokio::time::sleep(Duration::from_secs(delay)).await;
            delay = (delay * 2).min(60);
        }
    }
}

fn configure_session_socket(stream: &TcpStream) -> std::io::Result<()> {
    let options = socket2::TcpKeepalive::new()
        .with_time(Duration::from_secs(60))
        .with_interval(Duration::from_secs(10))
        .with_retries(3);
    socket2::SockRef::from(stream).set_tcp_keepalive(&options)
}
