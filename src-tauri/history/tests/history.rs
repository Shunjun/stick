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
    assert_eq!(db.list("b", None, 10).unwrap().len(), 2);
}
#[test]
fn retention_limits_payload_bytes_and_row_count() {
    let mut db = History::open(":memory:").unwrap();
    assert!(db.append(&"x".repeat(MAX_TEXT + 1), "A", None).is_err());
    let big = "x".repeat(MAX_TEXT);
    for _ in 0..MAX_BYTES / MAX_TEXT + 2 {
        db.append(&big, "A", None).unwrap();
    }
    assert_eq!(db.list("", None, 100).unwrap().len(), MAX_BYTES / MAX_TEXT);
    for _ in 0..MAX_ROWS + 5 {
        db.append("a", "A", None).unwrap();
    }
    let newest = db.list("", None, 1).unwrap()[0].id;
    assert!(db.get(newest - MAX_ROWS as i64).is_err());
    assert_eq!(db.get(newest - MAX_ROWS as i64 + 1).unwrap(), "a");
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
    for _ in 0..23 {
        db.append("newer", "B", None).unwrap();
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
