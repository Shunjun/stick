# Three-device LAN integration test

Run from the repository root on a host with an IPv4 multicast interface.

```sh
CARGO_TARGET_DIR="$PWD/crates/stick-net/target" cargo test --locked --manifest-path tests/lan/Cargo.toml
```

The three devices use public stick-net nodes, real discovery and TCP sockets, and separate SQLite histories in a temporary directory. The Rust harness drives the host-side copy, commit and ACK sequence explicitly. Tauri command wiring, OS clipboard events, mobile discovery permissions and native lifecycle callbacks require app-host or device testing.
