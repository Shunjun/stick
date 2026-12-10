# stick-net

The host starts a node with `Node::start(identity_path: PathBuf, device_name: String).await -> anyhow::Result<(Node, tokio::sync::mpsc::Receiver<Event>)>`. Node is cloneable. The identity path is a file in the application's private data directory.

- `node.create_invite().await -> Result<String>` creates the group on demand.
- `node.join_group(&str).await -> Result<()>` enrolls a fresh device.
- `node.group_id() -> Option<String>` and `node.peers() -> Vec<Peer>` provide snapshots. Peer has public String fields id and name. All listed peers are online.
- `node.send_text(event_id: String, text: String) -> Result<Vec<String>>` returns the peer IDs online at submission. Use a fresh, globally unique event ID of at most 64 ASCII bytes for each copy.
- Event variants: `PeersChanged`, `Received { peer: Peer, event_id: String, text: String, receipt: Receipt }`, `Delivered { peer_id: String, event_id: String }`. Call `receipt.ack()` after committing the event or establishing that a duplicate was already committed. Dropping the receipt skips confirmation.
- `node.shutdown()` stops the network. All operations use anyhow::Result where indicated.
