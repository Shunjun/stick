use stick_history::*;

#[test]
fn remote_retries_survive_deletion_and_local_repeats_are_new() {
    let mut db = History::open(":memory:").unwrap();
    let record = db
        .append("abc", "B", Some(("device-B", "event")))
        .unwrap()
        .unwrap();
    db.delete(record.id).unwrap();
    assert!(db
        .append("abc", "B", Some(("device-B", "event")))
        .unwrap()
        .is_none());
    for _ in 0..2 {
        db.append("abc", "A", None).unwrap();
    }
    assert_eq!(db.list("b", None, 10).unwrap().len(), 1);
}
#[test]
fn retention_limits_payload_bytes_and_row_count() {
    let mut db = History::open(":memory:").unwrap();
    assert!(db.append(&"x".repeat(MAX_TEXT + 1), "A", None).is_err());
    let big = "x".repeat(MAX_TEXT - 2);
    for i in 0..MAX_BYTES / MAX_TEXT + 2 {
        db.append(&format!("{i:02}{big}"), "A", None).unwrap();
    }
    assert_eq!(db.list("", None, 100).unwrap().len(), MAX_BYTES / MAX_TEXT);
    for i in 0..MAX_ROWS + 5 {
        db.append(&i.to_string(), "A", None).unwrap();
    }
    let newest = db.list("", None, 1).unwrap()[0].id;
    assert!(db.get(newest - MAX_ROWS as i64).is_err());
    assert_eq!(db.get(newest - MAX_ROWS as i64 + 1).unwrap(), "5");
}
#[test]
fn echo_guard_tracks_revisions_even_when_text_repeats() {
    let mut seen = Revision::default();
    seen.baseline(8);
    assert!(!seen.changed(8));
    assert!(seen.changed(9));
    seen.baseline(10); // our write
    assert!(!seen.changed(10));
    assert!(seen.changed(11)); // independent copy of identical text
}
#[test]
fn private_invites_never_enter_history_from_either_source() {
    let mut db = History::open(":memory:").unwrap();
    for remote in [None, Some(("peer", "event"))] {
        assert!(db.append(" stick-invite:v1:private", "A", remote).is_err());
    }
    assert!(db.list("", None, 1).unwrap().is_empty());
}
#[test]
fn reopening_preserves_remote_ids_and_bounded_known_members() {
    let file = std::env::temp_dir().join(format!(
        "stick-history-test-{}-{:?}.sqlite",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    {
        let mut db = History::open(&file).unwrap();
        db.append("from B", "B", Some(("key-B", "event-1")))
            .unwrap();
        for n in 0..130 {
            db.remember_peer(&format!("id-{n}"), "old name").unwrap();
        }
        db.remember_peer("id-129", "new name").unwrap();
    }
    {
        let mut db = History::open(&file).unwrap();
        assert!(db
            .append("from B", "B", Some(("key-B", "event-1")))
            .unwrap()
            .is_none());
        assert_eq!(db.list("", None, 10).unwrap().len(), 1);
        let peers = db.known_peers().unwrap();
        assert_eq!(peers.len(), 128);
        assert_eq!(peers.last().unwrap().1, "new name");
    }
    std::fs::remove_file(file).unwrap();
}

#[test]
fn panel_reads_bounded_previews_and_pastes_original_without_history_writes() {
    let mut db = History::open(":memory:").unwrap();
    let prefix = "😀".repeat(96);
    let original = format!("{prefix}检索_%");
    let id = db.append(&original, "A", None).unwrap().unwrap().id;
    for i in 0..23 {
        db.append(&format!("newer{i}"), "B", None).unwrap();
    }
    let recent = db.previews("").unwrap();
    assert_eq!(recent.len(), 20);
    assert!(recent.windows(2).all(|w| w[0].0 > w[1].0));
    for _ in 0..3 {
        assert_eq!(db.previews("检索_%").unwrap(), vec![(id, prefix.clone())]);
        assert_eq!(db.get(id).unwrap(), original);
    }
    assert_eq!(db.list("", None, 100).unwrap().len(), 24);
    db.delete(id).unwrap();
    assert!(db.get(id).is_err());
}

#[test]
fn repeat_promotes_stable_id_and_retry_leaves_latest_event_intact() {
    let mut db = History::open(":memory:").unwrap();
    let first = db.append("A", "local", None).unwrap().unwrap();
    let b = db.append("B", "local", None).unwrap().unwrap();
    let remote = db
        .append("A", "remote", Some(("peer", "1")))
        .unwrap()
        .unwrap();
    assert_eq!(first.id, remote.id);
    assert!(remote.recency > b.recency);
    assert_eq!(db.list("", Some(remote.recency), 1).unwrap()[0].id, b.id);
    assert_eq!(db.previews("").unwrap()[0].0, first.id);
    let last = db.append("A", "local", None).unwrap().unwrap();
    assert!(db
        .append("A", "remote", Some(("peer", "1")))
        .unwrap()
        .is_none());
    let rows = db.list("", None, 10).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (
            rows[0].id,
            rows[0].recency,
            rows[0].source.as_str(),
            rows[0].created_at
        ),
        (first.id, last.recency, "local", last.created_at)
    );
    for row in rows {
        db.delete(row.id).unwrap();
    }
    assert!(db.append("A", "local", None).unwrap().unwrap().recency > last.recency);
}

#[test]
fn equality_compares_all_utf8_bytes() {
    let mut db = History::open(":memory:").unwrap();
    let variants = [
        "a", "A", " a", "a ", "a\n", "a\r\n", "a\0b", "a\0c", "é", "e\u{301}",
    ];
    for text in variants {
        db.append(text, "local", None).unwrap();
    }
    for text in variants {
        db.append(text, "peer", None).unwrap();
    }
    assert_eq!(db.list("", None, 100).unwrap().len(), variants.len());
}

#[test]
fn eviction_uses_last_copy_even_for_old_ids() {
    let mut db = History::open(":memory:").unwrap();
    for i in 0..MAX_ROWS {
        db.append(&i.to_string(), "local", None).unwrap();
    }
    let first = db.append("0", "local", None).unwrap().unwrap();
    let added = db.append("new", "local", None).unwrap().unwrap();
    assert_eq!(added.pruned_through, Some(2));
    assert_eq!(db.get(first.id).unwrap(), "0");
    assert!(db.get(2).is_err());
    for i in 2..MAX_ROWS {
        db.append(&i.to_string(), "peer", None).unwrap();
    }
    let next = db.append("next", "local", None).unwrap().unwrap();
    assert_eq!(next.pruned_through, Some(first.recency));
    assert!(db.get(first.id).is_err());
}

#[test]
fn migration_rebuilds_totals_preserves_peers_retries_and_old_sequence() {
    let file = std::env::temp_dir().join(format!("stick-migration-{}.sqlite", std::process::id()));
    let raw = rusqlite::Connection::open(&file).unwrap();
    raw.execute_batch("CREATE TABLE history(id INTEGER PRIMARY KEY AUTOINCREMENT,text TEXT NOT NULL,source TEXT NOT NULL,created INTEGER NOT NULL,size INTEGER NOT NULL);
        CREATE TABLE seen(id INTEGER PRIMARY KEY,peer TEXT NOT NULL,event TEXT NOT NULL,UNIQUE(peer,event));
        CREATE TABLE peers(id INTEGER PRIMARY KEY,identity TEXT NOT NULL UNIQUE,name TEXT NOT NULL);
        CREATE TABLE totals(id INTEGER PRIMARY KEY,bytes INTEGER NOT NULL,rows INTEGER NOT NULL);
        INSERT INTO history VALUES(1,'A','local',50,1),(2,'B','local',60,1),(3,'A','peer',40,1),(90,'gone','local',70,4);
        DELETE FROM history WHERE id=90;
        INSERT INTO totals VALUES(1,999,999);
        INSERT INTO peers VALUES(1,'p','peer');
        INSERT INTO seen VALUES(1,'p','event');").unwrap();
    let mut db = History::open(&file).unwrap();
    let rows = db.list("", None, 10).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (rows[0].id, rows[0].created_at, rows[0].source.as_str()),
        (3, 40, "peer")
    );
    assert_eq!(db.known_peers().unwrap(), vec![("p".into(), "peer".into())]);
    assert!(db
        .append("A", "peer", Some(("p", "event")))
        .unwrap()
        .is_none());
    assert_eq!(
        raw.query_row("SELECT rows,bytes FROM totals", [], |r| Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?
        )))
        .unwrap(),
        (2, 2)
    );
    let mut second = History::open(&file).unwrap();
    std::thread::scope(|s| {
        s.spawn(|| {
            for _ in 0..20 {
                db.append("A", "peer", None).unwrap();
            }
        });
        s.spawn(|| {
            for _ in 0..20 {
                second.append("A", "local", None).unwrap();
            }
        });
    });
    assert_eq!(db.list("", None, 1).unwrap()[0].recency, 130);
    drop((db, second, raw));
    std::fs::remove_file(file).unwrap();
}
