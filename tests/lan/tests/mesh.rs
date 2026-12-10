use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use stick_history::History;
use stick_net::{Event, Node, Receipt};
use tempfile::tempdir;
use tokio::{sync::mpsc::Receiver, time::timeout};

const DEADLINE: Duration = Duration::from_secs(75);
const QUIET: Duration = Duration::from_millis(400);

struct Device {
    name: &'static str,
    node: Node,
    events: Receiver<Event>,
    db: PathBuf,
}

impl Drop for Device {
    fn drop(&mut self) {
        self.node.shutdown();
    }
}

impl Device {
    async fn start(root: &Path, name: &'static str) -> Self {
        let (node, events) = Node::start(root.join(name), name.into()).await.unwrap();
        Self {
            name,
            node,
            events,
            db: root.join(format!("{name}.sqlite")),
        }
    }

    async fn peers(&mut self, expected: &[&str]) {
        timeout(DEADLINE, async {
            loop {
                let mut actual: Vec<_> = self.node.peers().into_iter().map(|p| p.name).collect();
                actual.sort();
                if actual == expected {
                    break;
                }
                assert!(
                    matches!(self.events.recv().await, Some(Event::PeersChanged)),
                    "{} received unexpected data during topology change",
                    self.name
                );
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{} timed out waiting for {expected:?}", self.name));
    }

    fn peer_id(&self, name: &str) -> String {
        self.node
            .peers()
            .into_iter()
            .find(|p| p.name == name)
            .unwrap()
            .id
    }

    fn copy(&self, event: &str, text: &str, recipients: &[String]) {
        assert!(History::open(&self.db)
            .unwrap()
            .append(text, self.name, None)
            .unwrap()
            .is_some());
        self.send(event, text, recipients);
    }

    fn send(&self, event: &str, text: &str, recipients: &[String]) {
        let mut actual = self.node.send_text(event.into(), text.into()).unwrap();
        actual.sort();
        let mut expected = recipients.to_vec();
        expected.sort();
        assert_eq!(actual, expected);
    }

    async fn data(&mut self) -> Event {
        loop {
            match self.events.recv().await.expect("event stream closed") {
                Event::PeersChanged => continue,
                event => return event,
            }
        }
    }

    async fn receive(&mut self, sender: &str, event: &str, payload: &str, new: bool) -> Receipt {
        let Event::Received {
            peer,
            event_id,
            text,
            receipt,
        } = timeout(DEADLINE, self.data()).await.unwrap()
        else {
            panic!("expected received event")
        };
        assert_eq!(peer.name, sender);
        assert_eq!(peer.id, self.peer_id(sender));
        assert_eq!(event_id, event);
        assert_eq!(text, payload);
        let row = History::open(&self.db)
            .unwrap()
            .append(&text, &peer.name, Some((&peer.id, &event_id)))
            .unwrap();
        assert_eq!(row.is_some(), new);
        let rows = History::open(&self.db)
            .unwrap()
            .list(payload, None, 100)
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!((&rows[0].source, &rows[0].text), (&peer.name, &text));
        receipt
    }

    async fn confirmed(&mut self, receiver: &str, event: &str) {
        let Event::Delivered { peer_id, event_id } = timeout(DEADLINE, self.data()).await.unwrap()
        else {
            panic!("expected delivery confirmation")
        };
        assert_eq!(peer_id, self.peer_id(receiver));
        assert_eq!(event_id, event);
    }

    async fn quiet(&mut self) {
        assert!(
            timeout(QUIET, self.data()).await.is_err(),
            "{} saw unexpected traffic",
            self.name
        );
    }

    fn history(&self, expected: &[(&str, &str)]) {
        let rows = History::open(&self.db)
            .unwrap()
            .list("", None, 100)
            .unwrap();
        let actual: Vec<_> = rows
            .iter()
            .map(|r| (r.source.as_str(), r.text.as_str()))
            .collect();
        assert_eq!(actual, expected, "{} history", self.name);
    }
}

#[tokio::test]
async fn transitive_membership_durable_delivery_and_reconnect() {
    timeout(Duration::from_secs(240), scenario())
        .await
        .expect("mesh scenario deadline");
}

async fn scenario() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let mut a = Device::start(root, "A").await;
    let mut b = Device::start(root, "B").await;
    let mut c = Device::start(root, "C").await;
    b.node
        .join_group(&a.node.create_invite().await.unwrap())
        .await
        .unwrap();
    c.node
        .join_group(&b.node.create_invite().await.unwrap())
        .await
        .unwrap();
    tokio::join!(
        a.peers(&["B", "C"]),
        b.peers(&["A", "C"]),
        c.peers(&["A", "B"])
    );
    let bid = a.peer_id("B");
    let cid = a.peer_id("C");

    a.copy("1", "shared", &[bid.clone(), cid.clone()]);
    let rb = b.receive("A", "1", "shared", true).await;
    let rc = c.receive("A", "1", "shared", true).await;
    a.quiet().await;
    rb.ack();
    a.confirmed("B", "1").await;
    rc.ack();
    a.confirmed("C", "1").await;

    drop(b);
    tokio::join!(a.peers(&["C"]), c.peers(&["A"]));
    a.copy("2", "direct", std::slice::from_ref(&cid));
    c.receive("A", "2", "direct", true).await.ack();
    a.confirmed("C", "2").await;
    a.history(&[("A", "direct"), ("A", "shared")]);
    drop(a);
    c.peers(&[]).await;
    c.quiet().await;
    c.copy("3", "offline", &[]);

    let mut b = Device::start(root, "B").await;
    tokio::join!(b.peers(&["C"]), c.peers(&["B"]));
    assert_eq!(c.peer_id("B"), bid);
    tokio::join!(b.quiet(), c.quiet());
    c.copy("4", "fresh", std::slice::from_ref(&bid));
    b.receive("C", "4", "fresh", true).await.ack();
    c.confirmed("B", "4").await;
    // Resubmit the same source event over a real connection.
    c.send("4", "fresh", &[bid]);
    b.receive("C", "4", "fresh", false).await.ack();
    c.confirmed("B", "4").await;
    b.copy("5", "reply", &[cid]);
    c.receive("B", "5", "reply", true).await.ack();
    b.confirmed("C", "5").await;
    b.history(&[("B", "reply"), ("C", "fresh"), ("A", "shared")]);
    c.history(&[
        ("B", "reply"),
        ("C", "fresh"),
        ("C", "offline"),
        ("A", "direct"),
        ("A", "shared"),
    ]);
}
