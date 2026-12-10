use super::*;
use mdns_sd::{ServiceEvent, ServiceInfo};
const SERVICE: &str = "_stick-v1._tcp.local.";
impl Node {
    pub(super) fn advertise(&self) -> Result<()> {
        let (Some(d), Some(group)) = (&self.0.discovery, self.group_id()) else {
            return Ok(());
        };
        let public = self.0.state.lock().identity.public;
        let id = B64.encode(public);
        let instance = public
            .iter()
            .take(16)
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let props = [("group", group.as_str()), ("peer", id.as_str())];
        let info = ServiceInfo::new(
            SERVICE,
            &instance,
            &format!("stick-{instance}.local."),
            "",
            self.0.port,
            &props[..],
        )?
        .enable_addr_auto();
        d.register(info)?;
        Ok(())
    }
    pub(super) fn discover(&self) -> Result<()> {
        let Some(d) = &self.0.discovery else {
            return Ok(());
        };
        if self.group_id().is_none() {
            return Ok(());
        }
        let rx = d.browse(SERVICE)?;
        self.advertise()?;
        let node = self.clone();
        tokio::spawn(async move {
            let mut candidates: HashMap<String, (String, Vec<SocketAddr>, CancellationToken)> =
                HashMap::new();
            loop {
                let ev = tokio::select! {_=node.0.stop.cancelled()=>break,r=rx.recv_async()=>match r{Ok(e)=>e,Err(_)=>break}};
                match ev {
                    ServiceEvent::ServiceResolved(info) => {
                        let Some(group) = node.group_id() else {
                            continue;
                        };
                        let Some(peer) = info.get_property_val_str("peer") else {
                            continue;
                        };
                        let own = B64.encode(node.0.state.lock().identity.public);
                        if info.get_property_val_str("group") != Some(&group)
                            || peer == own
                            || peer.len() != 43
                        {
                            continue;
                        }
                        let mut addrs: Vec<SocketAddr> = info
                            .get_addresses_v4()
                            .into_iter()
                            .take(8)
                            .map(|ip| (*ip, info.get_port()).into())
                            .collect();
                        addrs.sort();
                        if addrs.is_empty() {
                            continue;
                        }
                        let key = info.get_fullname().to_string();
                        if let Some((id, old, _)) = candidates.get(&key) {
                            if id == peer && *old == addrs {
                                continue;
                            }
                        } else if candidates.len() >= MAX_PEERS * 2 {
                            continue;
                        }
                        let stop = node.0.stop.child_token();
                        if let Some((_, _, old)) =
                            candidates.insert(key, (peer.to_string(), addrs.clone(), stop.clone()))
                        {
                            old.cancel()
                        }
                        let n = node.clone();
                        let id = peer.to_owned();
                        tokio::spawn(async move {
                            tokio::select! {_=stop.cancelled()=>(),_=n.reconnect(id,addrs)=>()}
                        });
                    }
                    ServiceEvent::ServiceRemoved(_, key) => {
                        if let Some((_, _, stop)) = candidates.remove(&key) {
                            stop.cancel()
                        }
                    }
                    _ => (),
                }
            }
        });
        Ok(())
    }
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
