//! System DNS-SD on iOS. Dropping a browse, registration or resolve operation
//! deallocates its DNSServiceRef. All operations belong to the foreground node.
use super::*;
use async_dnssd as dns;
use futures_util::{future, FutureExt, StreamExt};
use tokio::task::{AbortHandle, JoinSet};

const SERVICE: &str = "_stick-v1._tcp";
const DOMAIN: &str = "local.";

impl Node {
    pub(super) fn discover(&self) -> Result<()> {
        let Some(group) = self.group_id() else {
            return Ok(());
        };
        if !self.0.discovery {
            return Ok(());
        }
        let id = B64.encode(self.0.state.lock().identity.public);
        let mut txt = dns::TxtRecord::new();
        txt.set_value(b"group", group.as_bytes())
            .map_err(|_| anyhow!("invalid group TXT record"))?;
        txt.set_value(b"peer", id.as_bytes())
            .map_err(|_| anyhow!("invalid peer TXT record"))?;
        let node = self.clone();
        tokio::spawn(async move {
            let run = async {
                let mut delay = 1;
                loop {
                    let _ = node.browse(&id, &group, &txt).await;
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                    delay = (delay * 2).min(60);
                }
            };
            tokio::select! {
                _ = node.0.stop.cancelled() => (),
                _ = run => (),
            }
        });
        Ok(())
    }

    async fn browse(&self, own: &str, group: &str, txt: &dns::TxtRecord) -> Result<()> {
        let registration = dns::RegisterData {
            name: Some(own),
            domain: Some(DOMAIN),
            txt: txt.rdata(),
            ..Default::default()
        };
        let (_registered, _) = dns::register_extended(SERVICE, self.0.port, registration)?.await?;
        let mut browser = dns::browse_extended(
            SERVICE,
            dns::BrowseData {
                domain: Some(DOMAIN),
                ..Default::default()
            },
        );
        let mut tasks = JoinSet::new();
        let mut active = HashMap::<(dns::Interface, String), AbortHandle>::new();
        loop {
            let result = tokio::select! {
                event = browser.next() => event.ok_or(anyhow!("Bonjour browse ended"))??,
                _ = tasks.join_next(), if !tasks.is_empty() => {
                    active.retain(|_,task| !task.is_finished());
                    continue;
                }
            };
            let key = (result.interface, result.service_name.clone());
            if !result.flags.contains(dns::BrowsedFlags::ADD) {
                if let Some(task) = active.remove(&key) {
                    task.abort()
                }
                continue;
            }
            if active.contains_key(&key) || tasks.len() >= MAX_PEERS * 2 {
                continue;
            }
            let node = self.clone();
            let group = group.to_owned();
            let own = own.to_owned();
            let task = tasks.spawn(async move {
                let mut delay = 1;
                loop {
                    if node.watch_service(&result, &own, &group).await.is_ok() {
                        break;
                    }
                    tokio::time::sleep(Duration::from_secs(delay)).await;
                    delay = (delay * 2).min(60);
                }
            });
            active.insert(key, task);
        }
    }

    async fn watch_service(
        &self,
        service: &dns::BrowseResult,
        own: &str,
        group: &str,
    ) -> Result<()> {
        let mut resolve = service.resolve();
        let mut route = future::pending::<Result<()>>().boxed();
        loop {
            let update = tokio::select! {
                r=resolve.next()=>r.ok_or(anyhow!("Bonjour resolution ended"))??,
                r=&mut route=>return r,
            };
            let Some(txt) = dns::TxtRecord::parse(&update.txt) else {
                return Ok(());
            };
            if txt.get(b"group").flatten() != Some(group.as_bytes()) {
                return Ok(());
            }
            let Some(peer) = txt
                .get(b"peer")
                .flatten()
                .and_then(|v| std::str::from_utf8(v).ok())
            else {
                return Ok(());
            };
            if peer == own || peer.len() != 43 {
                return Ok(());
            }
            route = self.watch_addresses(update, peer.to_owned()).boxed();
        }
    }

    async fn watch_addresses(&self, service: dns::ResolveResult, peer: String) -> Result<()> {
        let mut records = service.resolve_socket_address();
        let mut addresses = Vec::new();
        let mut dial = future::pending::<()>().boxed();
        loop {
            let record = tokio::select! {
                r=records.next()=>r.ok_or(anyhow!("Bonjour address query ended"))??,
                _=&mut dial=>return Ok(()),
            };
            let addr: SocketAddr = record.address.into();
            if !addr.is_ipv4() {
                continue;
            }
            if record.flags.contains(dns::ResolvedHostFlags::ADD) {
                if addresses.contains(&addr) || addresses.len() >= 8 {
                    continue;
                }
                addresses.push(addr);
            } else {
                let Some(index) = addresses.iter().position(|a| a == &addr) else {
                    continue;
                };
                addresses.swap_remove(index);
            }
            dial = if addresses.is_empty() {
                future::pending().boxed()
            } else {
                self.reconnect(peer.clone(), addresses.clone()).boxed()
            };
        }
    }
}
