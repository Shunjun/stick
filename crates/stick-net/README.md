# stick-net

The host starts a node with `Node::start(identity_path: PathBuf, device_name: String).await -> anyhow::Result<(Node, tokio::sync::mpsc::Receiver<Event>)>`. Node is cloneable. The identity path is a file in the application's private data directory.

- `node.create_invite().await -> Result<String>` creates the group on demand.
- `node.join_group(&str).await -> Result<()>` enrolls a fresh device.
- `node.group_id() -> Option<String>` and `node.peers() -> Vec<Peer>` provide snapshots. Peer has public String fields id and name. All listed peers are online.
- `node.send_text(event_id: String, text: String) -> Result<Vec<String>>` returns the peer IDs online at submission. Use a fresh, globally unique event ID of at most 64 ASCII bytes for each copy.
- Event variants: `PeersChanged`, `Received { peer: Peer, event_id: String, text: String, receipt: Receipt }`, `Delivered { peer_id: String, event_id: String }`. Call `receipt.ack()` after committing the event or establishing that a duplicate was already committed. Dropping the receipt skips confirmation.
- `node.shutdown()` stops the network. All operations use anyhow::Result where indicated.

## Threat model and protocol

The IPv4 LAN, service advertisements and socket endpoints are untrusted. Discovery reveals a stable device identifier, a group identifier and connection metadata. Clipboard contents, human-readable names and enrollment credentials travel inside Snow's Noise XXpsk3 transport using X25519, ChaCha20-Poly1305 and SHA-256. The Noise static public key identifies a device. The group PSK proves enrollment and binds both static key proofs to a fresh ephemeral handshake. A member can admit other devices independently. Compromised members can share group credentials and read all text sent to them. There is no administrator, member revocation or recovery from endpoint compromise.

Invites must travel through a confidential, authenticated user-selected channel. Each contains a random 256-bit enrollment PSK, an issuer public key and connection addresses. Enrollment pins that key and uses its own protocol prologue. The issuer checks its monotonic two-minute deadline and consumes its one active invite under a lock after authentication and before transmitting the group PSK. Restart and invite replacement invalidate outstanding invites. Interrupted enrollment may require a new invite. Private keys and group material reside in an atomically replaced private file in the host's per-user data directory. Protect backups and the OS account.

TCP carries ordered, size-limited encrypted records. The session nonce sequence authenticates their order and fresh sessions use fresh keys. Only in-memory current-session queues exist. Disconnect discards pending deliveries. A malicious enrolled peer can originate repeated application events. The host persists a unique (peer ID, event ID) key and acknowledges only after transaction commit, including already committed duplicates. Transport-level delivery acknowledgments are accepted once per outstanding ID. A receipt targets only its original connection.

A node accepts up to 16 concurrent inbound handshakes, 16 active peers, 32 discovery candidates, 8 queued frames per connection, 32 in-flight outbound events per peer and 32 host events. Saturation closes the affected connection and leaves its deliveries unconfirmed. An authenticated but idle peer costs an open socket and sleeping futures. Connection attempts back off to one minute after failure. Resource exhaustion and deliberate interference with LAN availability remain possible.

The invite string begins with the exact public constant `INVITE_PREFIX = "stick-invite:v1:"`. Hosts should exclude this prefix from automatic clipboard capture. Joining requires the prefix and accepts at most 4096 bytes including it.
