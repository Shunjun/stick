use super::*;
use tempfile::TempDir;

async fn node(dir: &TempDir, name: &str) -> (Node, mpsc::Receiver<Event>) {
    Node::open(dir.path().join(name), name.into(), false)
        .await
        .unwrap()
}
fn local(n: &Node) -> SocketAddr {
    (Ipv4Addr::LOCALHOST, n.0.port).into()
}
fn id(n: &Node) -> String {
    B64.encode(n.0.state.lock().identity.public)
}
async fn invite(n: &Node) -> String {
    let token = n.create_invite().await.unwrap();
    assert!(token.starts_with("stick-invite:v1:"));
    let mut i = Invite::decode(&token).unwrap();
    i.addresses = vec![local(n)];
    i.encode().unwrap()
}
async fn next_data(rx: &mut mpsc::Receiver<Event>) -> Event {
    loop {
        match rx.recv().await.unwrap() {
            Event::PeersChanged => (),
            e => return e,
        }
    }
}
async fn until_count(n: &Node, count: usize) {
    timeout(DEADLINE, async {
        let mut changes = n.0.change.subscribe();
        loop {
            changes.borrow_and_update();
            if n.peers().len() == count {
                break;
            }
            changes.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn three_members_ack_after_commit_and_restart_without_replay() {
    let dir = TempDir::new().unwrap();
    let (a, _a_events) = node(&dir, "a").await;
    let (b, mut br) = node(&dir, "b").await;
    let (c, mut cr) = node(&dir, "c").await;
    b.join_group(&invite(&a).await).await.unwrap();
    c.join_group(&invite(&b).await).await.unwrap();
    until_count(&b, 2).await;
    a.shutdown();
    until_count(&b, 1).await;
    let msg = "中".repeat(MAX_TEXT / 3);
    assert_eq!(b.send_text("e1".into(), msg.clone()).unwrap(), vec![id(&c)]);
    let Event::Received {
        peer,
        text,
        receipt,
        ..
    } = timeout(DEADLINE, next_data(&mut cr)).await.unwrap()
    else {
        panic!("expected clipboard")
    };
    assert_eq!(peer.id, id(&b));
    assert_eq!(text, msg);
    assert!(timeout(Duration::from_millis(50), next_data(&mut br))
        .await
        .is_err());
    receipt.ack();
    assert!(
        matches!(timeout(DEADLINE,next_data(&mut br)).await.unwrap(),Event::Delivered{event_id,..} if event_id=="e1")
    );
    b.shutdown();
    until_count(&c, 0).await;
    assert!(c
        .send_text("offline".into(), "old".into())
        .unwrap()
        .is_empty());
    let (b, mut br) = node(&dir, "b").await;
    b.connect(local(&c), &id(&c)).await.unwrap();
    until_count(&c, 1).await;
    assert!(timeout(Duration::from_millis(100), next_data(&mut br))
        .await
        .is_err());
    let bid = id(&b);
    let cid = id(&c);
    let left = c.connect(local(&b), &bid);
    let right = b.connect(local(&c), &cid);
    let _ = tokio::join!(left, right);
    assert_eq!(b.peers().len(), 1);
    assert_eq!(c.peers().len(), 1);
    c.send_text("new".into(), "fresh".into()).unwrap();
    assert!(
        matches!(timeout(DEADLINE,next_data(&mut br)).await.unwrap(),Event::Received{text,..} if text=="fresh")
    );
    b.shutdown();
    c.shutdown();
}
#[tokio::test]
async fn rejects_used_expired_wrong_pin_and_unrelated_members() {
    let dir = TempDir::new().unwrap();
    let (a, _ar) = node(&dir, "a").await;
    let (b, _br) = node(&dir, "b").await;
    let (c, _cr) = node(&dir, "c").await;
    let token = invite(&a).await;
    assert!(b
        .join_group(token.strip_prefix(INVITE_PREFIX).unwrap())
        .await
        .is_err());
    assert!(b.join_group(&token.replace(":v1:", ":v2:")).await.is_err());
    assert!(b
        .join_group(&format!("{INVITE_PREFIX}{}", "a".repeat(4096)))
        .await
        .is_err());
    let mut changed = Invite::decode(&token).unwrap();
    changed.issuer = [0; 32];
    assert!(b.join_group(&changed.encode().unwrap()).await.is_err());
    assert!(b.group_id().is_none());
    b.join_group(&token).await.unwrap();
    assert!(c.join_group(&token).await.is_err());
    let token = invite(&a).await;
    a.0.state.lock().invite.as_mut().unwrap().1 = Instant::now();
    assert!(c.join_group(&token).await.is_err());
    c.create_invite().await.unwrap();
    assert!(c.connect(local(&a), &id(&a)).await.is_err());
    assert!(c.peers().is_empty());
    assert!(a
        .send_text("large".into(), "x".repeat(MAX_TEXT + 1))
        .is_err());
    a.shutdown();
    b.shutdown();
    c.shutdown();
}
#[tokio::test]
async fn malformed_authenticated_frame_disconnects_and_unacked_window_is_bounded() {
    let dir = TempDir::new().unwrap();
    let (a, _ar) = node(&dir, "a").await;
    let (b, mut br) = node(&dir, "b").await;
    b.join_group(&invite(&a).await).await.unwrap();
    until_count(&a, 1).await;
    for i in 0..32 {
        a.send_text(i.to_string(), "text".into()).unwrap();
        assert!(matches!(
            timeout(DEADLINE, next_data(&mut br)).await.unwrap(),
            Event::Received { .. }
        ));
    }
    a.send_text("overflow".into(), "x".into()).unwrap();
    until_count(&a, 0).await;
    until_count(&b, 0).await;
    let identity = b.0.state.lock().identity.clone();
    let mut stream = TcpStream::connect(local(&a)).await.unwrap();
    stream.write_u8(0).await.unwrap();
    let (c, _) = wire::handshake(
        &mut stream,
        true,
        0,
        &identity.private,
        &identity.group.unwrap(),
    )
    .await
    .unwrap();
    wire::send(&mut stream, &c, b"b").await.unwrap();
    wire::recv(&mut stream, &c, 128).await.unwrap();
    until_count(&a, 1).await;
    stream.write_u16(u16::MAX).await.unwrap();
    until_count(&a, 0).await;
    a.shutdown();
    b.shutdown();
}

/// Requires a working IPv4 multicast interface. Run explicitly on a LAN-capable host.
#[tokio::test]
#[ignore = "requires IPv4 multicast"]
async fn multicast_discovers_members_and_filters_another_group() {
    let dir = TempDir::new().unwrap();
    let (a, _ar) = Node::start(dir.path().join("a"), "a".into()).await.unwrap();
    let (b, _br) = Node::start(dir.path().join("b"), "b".into()).await.unwrap();
    let (c, _cr) = Node::start(dir.path().join("c"), "c".into()).await.unwrap();
    let (other, _or) = Node::start(dir.path().join("other"), "other".into())
        .await
        .unwrap();
    other.create_invite().await.unwrap();
    b.join_group(&invite(&a).await).await.unwrap();
    c.join_group(&invite(&b).await).await.unwrap();
    until_count(&a, 2).await;
    until_count(&c, 2).await;
    assert!(other.peers().is_empty());
    for n in [a, b, c, other] {
        n.shutdown();
    }
}

#[tokio::test]
async fn repeated_ciphertext_is_rejected_before_second_delivery() {
    let dir = TempDir::new().unwrap();
    let (a, mut ar) = node(&dir, "a").await;
    let (b, _br) = node(&dir, "b").await;
    b.join_group(&invite(&a).await).await.unwrap();
    until_count(&a, 1).await;
    b.shutdown();
    until_count(&a, 0).await;
    let identity = b.0.state.lock().identity.clone();
    let mut stream = TcpStream::connect(local(&a)).await.unwrap();
    stream.write_u8(0).await.unwrap();
    let (cipher, _) = wire::handshake(
        &mut stream,
        true,
        0,
        &identity.private,
        &identity.group.unwrap(),
    )
    .await
    .unwrap();
    wire::send(&mut stream, &cipher, b"b").await.unwrap();
    wire::recv(&mut stream, &cipher, 128).await.unwrap();
    let mut ciphertext = Vec::new();
    wire::send(&mut ciphertext, &cipher, &packet(1, "id", b"text"))
        .await
        .unwrap();
    stream.write_all(&ciphertext).await.unwrap();
    assert!(matches!(
        timeout(DEADLINE, next_data(&mut ar)).await.unwrap(),
        Event::Received { .. }
    ));
    stream.write_all(&ciphertext).await.unwrap();
    until_count(&a, 0).await;
    assert!(timeout(Duration::from_millis(60), next_data(&mut ar))
        .await
        .is_err());
    a.shutdown();
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn both_ends_enable_kernel_keepalive_with_bounded_probe_times() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let (client, server) = tokio::join!(
        TcpStream::connect(listener.local_addr().unwrap()),
        listener.accept()
    );
    for stream in [client.unwrap(), server.unwrap().0] {
        configure_session_socket(&stream).unwrap();
        let socket = socket2::SockRef::from(&stream);
        assert!(socket.keepalive().unwrap());
        assert_eq!(
            socket.tcp_keepalive_time().unwrap(),
            Duration::from_secs(60)
        );
        assert_eq!(
            socket.tcp_keepalive_interval().unwrap(),
            Duration::from_secs(10)
        );
        assert_eq!(socket.tcp_keepalive_retries().unwrap(), 3);
    }
}

#[tokio::test]
async fn kernel_disconnect_releases_old_generation_for_same_device() {
    let dir = TempDir::new().unwrap();
    let (a, _ar) = node(&dir, "a").await;
    let (b, _br) = node(&dir, "b").await;
    b.join_group(&invite(&a).await).await.unwrap();
    until_count(&a, 1).await;
    let keys = b.0.state.lock().identity.clone();
    b.shutdown();
    until_count(&a, 0).await;

    let mut stream = TcpStream::connect(local(&a)).await.unwrap();
    stream.write_u8(0).await.unwrap();
    let (cipher, _) = wire::handshake(&mut stream, true, 0, &keys.private, &keys.group.unwrap())
        .await
        .unwrap();
    wire::send(&mut stream, &cipher, b"b").await.unwrap();
    wire::recv(&mut stream, &cipher, 128).await.unwrap();
    until_count(&a, 1).await;
    // An abortive close makes the kernel report a connection failure immediately.
    socket2::SockRef::from(&stream)
        .set_linger(Some(Duration::ZERO))
        .unwrap();
    drop(stream);
    until_count(&a, 0).await;

    let (b, mut br) = node(&dir, "b").await;
    b.connect(local(&a), &id(&a)).await.unwrap();
    until_count(&a, 1).await;
    assert_eq!(
        a.send_text("after-reset".into(), "new".into()).unwrap(),
        vec![id(&b)]
    );
    assert!(
        matches!(timeout(DEADLINE,next_data(&mut br)).await.unwrap(),Event::Received {event_id,..} if event_id=="after-reset")
    );
    b.shutdown();
    a.shutdown();
}

#[tokio::test]
async fn image_is_pulled_by_one_peer_only_and_offline_source_fails() {
    let dir = TempDir::new().unwrap();
    let (a, mut ar) = node(&dir, "a").await;
    let (b, mut br) = node(&dir, "b").await;
    let (c, mut cr) = node(&dir, "c").await;
    b.join_group(&invite(&a).await).await.unwrap();
    c.join_group(&invite(&a).await).await.unwrap();
    until_count(&a, 2).await;
    timeout(DEADLINE, async {
        while a.image_peers() != 2 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    a.offer_image("ticket", b"preview").unwrap();
    for rx in [&mut br, &mut cr] {
        let Event::ImageOffered { peer, key, preview } =
            timeout(DEADLINE, next_data(rx)).await.unwrap()
        else {
            panic!()
        };
        assert_eq!(peer.id, id(&a));
        assert_eq!(key, "ticket");
        assert_eq!(preview, b"preview");
    }
    assert!(timeout(Duration::from_millis(40), next_data(&mut ar))
        .await
        .is_err());
    let bytes = vec![14u8; MAX_TEXT * 3 + 11];
    let source = id(&a);
    let (got, ()) = tokio::join!(b.pull_image(&source, "ticket"), async {
        let Event::ImageRequested { key, reply } =
            timeout(DEADLINE, next_data(&mut ar)).await.unwrap()
        else {
            panic!()
        };
        assert_eq!(key, "ticket");
        reply.send(Some(&bytes)).await.unwrap();
    });
    assert_eq!(got.unwrap(), bytes);
    assert!(timeout(Duration::from_millis(50), next_data(&mut cr))
        .await
        .is_err());
    let (missing, ()) = tokio::join!(b.pull_image(&source, "missing"), async {
        let Event::ImageRequested { reply, .. } =
            timeout(DEADLINE, next_data(&mut ar)).await.unwrap()
        else {
            panic!()
        };
        reply.send(None).await.unwrap();
    });
    assert!(missing.is_err());
    a.shutdown();
    until_count(&b, 0).await;
    assert!(b.pull_image(&source, "ticket").await.is_err());
    b.shutdown();
    c.shutdown();
}
