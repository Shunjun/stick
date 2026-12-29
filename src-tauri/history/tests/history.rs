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

#[test]
fn shelf_filters_before_paging_preserve_payloads() {
    let mut db = History::open(":memory:").unwrap();
    for (value, kind, detail) in [
        (" #fC0\n", "color", "#ffcc00"),
        ("#11223388", "color", "#11223388"),
        ("FFC300", "color", "#ffc300"),
        ("rgb(12, 34, 56)", "color", "#0c2238"),
        ("rgba(255,0,0,0.5)", "color", "#ff000080"),
        ("hsl(120, 100%, 50%)", "color", "#00ff00"),
        ("hsl(240deg 100% 50% / 50%)", "color", "#0000ff80"),
        ("RGB(255 0 125)", "color", "#ff007d"),
        ("https://EXAMPLE.org/foo?q=bar", "link", "example.org"),
        ("www.example.org/path", "link", "www.example.org"),
        ("123456", "text", ""),
        ("rgb(300,1,2)", "text", ""),
        ("rgb(2,,3,4)", "text", ""),
        ("rgb(255 0 125 0.4)", "text", ""),
        ("rgb(1, 2, 3 / .1)", "text", ""),
        ("foo #fc0", "text", ""),
        ("https://a.b and more", "text", ""),
        ("javascript:alert(1)", "text", ""),
    ] {
        let e = db.append(value, "local", None).unwrap().unwrap();
        assert_eq!(
            (e.kind.as_str(), e.detail.as_str()),
            (kind, detail),
            "{value}"
        );
        assert_eq!(db.get(e.id).unwrap(), value);
    }
    for i in 0..35 {
        db.append(&format!("new text {i}"), "local", None).unwrap();
    }
    let page = db.filtered("example", "link", None, 1).unwrap();
    let next = db
        .filtered("example", "link", Some(page[0].recency), 1)
        .unwrap();
    assert_eq!(next[0].detail, "example.org");
    assert_eq!(db.count("", "color").unwrap(), 8);
    assert_eq!(db.cards("fc0", "color").unwrap().len(), 1);
    assert_eq!(db.cards("", "all").unwrap().len(), 20);
    assert_eq!(db.count("example", "text").unwrap(), 0);
}
#[test]
fn pictures_are_local_binary_entries_and_never_text() {
    let mut db = History::open(":memory:").unwrap();
    let pixels = [17, 40, 90, 255, 9, 11, 1, 10];
    assert!(Picture::encode(10, 10, &pixels).is_err());
    assert!(Picture::encode(u32::MAX, 10, &pixels).is_err());
    let image = Picture::encode(2, 1, &pixels).unwrap();
    let a = db.add_image(&image, "Sketch", None).unwrap();
    assert!(db.get(a.id).is_err());
    assert_eq!(
        db.picture(a.id)
            .unwrap()
            .unwrap()
            .pixels()
            .unwrap()
            .as_raw(),
        &pixels
    );
    assert!(!db.cards("", "image").unwrap()[0]
        .thumbnail
        .as_ref()
        .unwrap()
        .is_empty());
    let text = db.append("2 × 1", "a", None).unwrap().unwrap();
    let b = db.add_image(&image, "Preview", None).unwrap();
    assert_eq!(a.id, b.id);
    assert!(b.recency > text.recency);
    assert_eq!(db.count("", "image").unwrap(), 1);
    assert_eq!(db.list("", None, 10).unwrap().len(), 2);
    assert_eq!(db.cards("", "image").unwrap()[0].source, "Preview");
    db.delete(a.id).unwrap();
    assert!(db.picture(a.id).unwrap().is_none());
    assert_eq!(db.count("", "all").unwrap(), 1);
}

#[test]
fn version_one_becomes_filterable_and_keeps_images_and_preferences_after_restart() {
    let file = std::env::temp_dir().join(format!("stick-v1-{}.sqlite", std::process::id()));
    let raw = rusqlite::Connection::open(&file).unwrap();
    raw.execute_batch("
        PRAGMA user_version=1;
        CREATE TABLE history(id INTEGER PRIMARY KEY,text TEXT NOT NULL UNIQUE,size INTEGER NOT NULL);
        CREATE TABLE latest(id INTEGER PRIMARY KEY REFERENCES history,source TEXT NOT NULL,created INTEGER NOT NULL,recency INTEGER NOT NULL UNIQUE);
        CREATE TABLE totals(id INTEGER PRIMARY KEY,bytes INTEGER NOT NULL,rows INTEGER NOT NULL,clock INTEGER NOT NULL);
        INSERT INTO history VALUES(5,'#Ff0',4),(7,'https://example.org',19);
        INSERT INTO latest VALUES(5,'Sketch',100,20),(7,'Browser',200,10);
        INSERT INTO totals VALUES(1,23,2,20);
    ").unwrap();
    let mut db = History::open(&file).unwrap();
    let colors = db.cards("", "color").unwrap();
    assert_eq!(colors[0].detail, "#ffff00");
    assert_eq!(colors[0].recency, 20);
    assert_eq!(db.get(5).unwrap(), "#Ff0");
    assert_eq!(db.cards("exa", "link").unwrap()[0].source, "Browser");
    assert!(db.capture_images().unwrap());
    db.set_capture_images(false).unwrap();
    let image = Picture::encode(1, 1, &[1, 2, 3, 255]).unwrap();
    let id = db.add_image(&image, "Editor", None).unwrap().id;
    assert_eq!(id, 21);
    drop(db);
    let mut reopened = History::open(&file).unwrap();
    assert!(!reopened.capture_images().unwrap());
    assert_eq!(
        reopened
            .picture(id)
            .unwrap()
            .unwrap()
            .pixels()
            .unwrap()
            .as_raw(),
        &[1, 2, 3, 255]
    );
    reopened.delete(id).unwrap();
    assert_eq!(
        raw.query_row("SELECT bytes,rows,image_bytes FROM totals", [], |r| Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, i64>(2)?
        )))
        .unwrap(),
        (23, 2, 0)
    );
    drop((reopened, raw));
    std::fs::remove_file(file).unwrap();
}

#[test]
fn text_budget_evicts_text_without_losing_older_pictures() {
    let mut db = History::open(":memory:").unwrap();
    let pic = Picture::encode(1, 1, &[2, 3, 4, 255]).unwrap();
    let id = db.add_image(&pic, "Editor", None).unwrap().id;
    let old = db.append("A", "Text", None).unwrap().unwrap();
    let body = "b".repeat(MAX_TEXT - 2);
    for i in 0..MAX_BYTES / MAX_TEXT {
        let e = db
            .append(&format!("{i:02}{body}"), "Editor", None)
            .unwrap()
            .unwrap();
        if i + 1 == MAX_BYTES / MAX_TEXT {
            assert_eq!(e.evicted_ids, vec![old.id]);
            assert_eq!(e.pruned_through, None);
        }
    }
    assert!(db.picture(id).unwrap().is_some());
}

#[test]
fn source_icon_tracks_local_app_and_is_cleared_on_remote_copy() {
    let mut db = History::open(":memory:").unwrap();
    let icon = encode_icon(&[255; 32 * 32 * 4]).unwrap();
    let entry = db.local_text("hello", "Editor", Some(&icon)).unwrap();
    let stored = db.cards("hello", "all").unwrap().remove(0);
    assert_eq!(stored.icon, entry.icon);
    assert_eq!(
        thumbnail_rgba(stored.icon.as_deref().unwrap())
            .unwrap()
            .dimensions(),
        (32, 32)
    );
    db.append("hello", "Phone", Some(("p", "1"))).unwrap();
    let peer = db.cards("hello", "all").unwrap().remove(0);
    assert_eq!(peer.id, entry.id);
    assert!(peer.icon.is_none());
}

#[test]
fn startup_removes_day_old_images_and_keeps_text() {
    let path = std::env::temp_dir().join(format!("stick-expire-{}.sqlite", std::process::id()));
    let mut db = History::open(&path).unwrap();
    let pic = Picture::encode(1, 1, &[0, 1, 2, 255]).unwrap();
    let entry = db.add_image(&pic, "editor", None).unwrap();
    db.append("keep", "editor", None).unwrap();
    drop(db);
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute("UPDATE latest SET created=created-86400001", [])
        .unwrap();
    let db = History::open(&path).unwrap();
    assert_eq!(db.count("", "image").unwrap(), 0);
    assert!(db.picture(entry.id).unwrap().is_none());
    assert_eq!(db.count("", "text").unwrap(), 1);
    assert_eq!(
        raw.query_row("SELECT image_bytes FROM totals", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    drop((db, raw));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn retention_preview_is_non_destructive_and_limits_survive_reopen() {
    let path = std::env::temp_dir().join(format!("stick-policy-{}.sqlite", std::process::id()));
    let mut db = History::open(&path).unwrap();
    for s in ["old", "one", "two", "three"] {
        db.append(s, "Phone", None).unwrap();
    }
    let raw = rusqlite::Connection::open(&path).unwrap();
    raw.execute("UPDATE latest SET created=created-7200000 WHERE id=1", [])
        .unwrap();
    let mut policy = Settings {
        hours: 1,
        limit: 2,
        image_hours: 24,
        edge: Edge::Left,
        ..Default::default()
    };
    assert_eq!(db.preview_retention(policy).unwrap(), 2);
    assert_eq!(db.count("", "all").unwrap(), 4);
    assert!(db.save_settings(policy, 0).is_err());
    assert_eq!(db.save_settings(policy, 2).unwrap().len(), 2);
    drop(db);
    let mut db = History::open(&path).unwrap();
    assert_eq!(db.settings().unwrap(), policy);
    db.append("four", "here", None).unwrap();
    assert_eq!(db.count("", "all").unwrap(), 2);
    assert_eq!(db.count("three", "text").unwrap(), 1);
    policy.limit = 0;
    assert!(db.save_settings(policy, 0).is_err());
    raw.execute("UPDATE latest SET created=created-3600001", [])
        .unwrap();
    assert_eq!(db.expire().unwrap().len(), 2);
    drop((db, raw));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn only_announced_images_can_be_pulled_and_late_bytes_cannot_revive_deleted_images() {
    let mut a = History::open(":memory:").unwrap();
    let mut b = History::open(":memory:").unwrap();
    let pic = Picture::encode(300, 200, &[255; 300 * 200 * 4]).unwrap();
    let local = a.add_image(&pic, "A", None).unwrap();
    assert!(a.shared_png("private").unwrap().is_none());
    a.share(local.id, "ticket").unwrap();
    let data = pic.offer().unwrap();
    assert!(Picture::from_offer(&data[..20]).is_err());
    let preview = Picture::from_offer(&data).unwrap();
    let e = b
        .remote_image(&preview, "A", "peer", "ticket")
        .unwrap()
        .unwrap();
    assert_eq!(e.remote.as_deref(), Some("peer"));
    assert!(b.picture(e.id).unwrap().is_none());
    assert_eq!(b.image_source(e.id).unwrap().unwrap().1, "ticket");
    assert!(b
        .remote_image(&preview, "A", "peer", "ticket")
        .unwrap()
        .is_none());
    let png = a.shared_png("ticket").unwrap().unwrap();
    assert!(b.cache_image(e.id, b"bad").is_err());
    b.cache_image(e.id, &png).unwrap();
    assert_eq!(
        b.picture(e.id)
            .unwrap()
            .unwrap()
            .pixels()
            .unwrap()
            .dimensions(),
        (300, 200)
    );
    assert!(b.cards("", "image").unwrap()[0].remote.is_none());
    assert!(b.shared_png("ticket").unwrap().is_none());
    b.delete(e.id).unwrap();
    assert!(b.cache_image(e.id, &png).is_err());
    assert_eq!(b.count("", "image").unwrap(), 0);
    a.delete(local.id).unwrap();
    assert!(a.shared_png("ticket").unwrap().is_none());
}

#[test]
fn small_images_send_only_a_reduced_preview_and_disabling_sync_revokes_offers() {
    let mut db = History::open(":memory:").unwrap();
    let original = Picture::encode(48, 28, &[123; 48 * 28 * 4]).unwrap();
    let offer = original.offer().unwrap();
    assert_ne!(&offer[40..], original.bytes());
    let thumb = Picture::from_offer(&offer).unwrap();
    let mut other = History::open(":memory:").unwrap();
    let row = other
        .remote_image(&thumb, "A", "peer", "key")
        .unwrap()
        .unwrap();
    assert_eq!(row.detail, "48 × 28");
    assert!(
        thumbnail_rgba(row.thumbnail.as_ref().unwrap())
            .unwrap()
            .width()
            < 48
    );
    let id = db.add_image(&original, "A", None).unwrap().id;
    db.share(id, "key").unwrap();
    db.save_settings(
        Settings {
            sync_images: false,
            ..Default::default()
        },
        0,
    )
    .unwrap();
    db.save_settings(Settings::default(), 0).unwrap();
    assert!(db.shared_png("key").unwrap().is_none());
    assert!(db.picture(id).unwrap().is_some());
}

#[test]
fn paging_can_reach_older_filtered_history() {
    let mut db = History::open(":memory:").unwrap();
    for i in 0..54 {
        db.append(&format!("letter {i}"), "editor", None).unwrap();
    }
    db.append("#abcdef", "editor", None).unwrap();
    let page = db.card_page("letter", "text", 40).unwrap();
    assert_eq!(page.len(), 14);
    assert_eq!(page.last().unwrap().text, "letter 0");
}
