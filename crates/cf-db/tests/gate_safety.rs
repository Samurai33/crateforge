//! Release gate step 3 (SYS-01): restoring a library from an auto-backup is row-identical.
#![allow(clippy::unwrap_used)] // tests

use cf_db::Db;

fn dump(db: &Db) -> Vec<String> {
    db.read(|c| {
        let mut out = Vec::new();
        for sql in [
            "SELECT id || '|' || path || '|' || COALESCE(title,'') || '|' || COALESCE(bpm,'') FROM track ORDER BY id",
            "SELECT id || '|' || name || '|' || kind FROM playlist ORDER BY id",
            "SELECT playlist_id || '|' || position || '|' || track_id FROM playlist_track ORDER BY 1",
        ] {
            let mut st = c.prepare(sql)?;
            let rows = st.query_map([], |r| r.get::<_, String>(0))?;
            for r in rows {
                out.push(r?);
            }
        }
        Ok(out)
    })
    .unwrap()
}

#[test]
fn restore_from_backup_is_row_identical() {
    let dir = std::env::temp_dir().join(format!("cf-gate-restore-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = Db::open(&dir.join("library.db")).unwrap();
    db.write(|tx| {
        for i in 1..=50 {
            tx.execute(
                "INSERT INTO track (id, path, path_lc, title, bpm, date_added, date_modified)
                 VALUES (?1, ?2, ?2, ?3, 120.5, 0, 0)",
                rusqlite::params![i, format!("/m/{i}.mp3"), format!("Track {i}")],
            )?;
        }
        tx.execute(
            "INSERT INTO playlist (id, name, kind, sort_index, created_at, updated_at) VALUES (1, 'Set', 'playlist', 0, 0, 0)",
            [],
        )?;
        for i in 1..=5 {
            tx.execute(
                "INSERT INTO playlist_track (playlist_id, track_id, position) VALUES (1, ?1, ?1)",
                [i],
            )?;
        }
        Ok(())
    })
    .unwrap();
    let before = dump(&db);
    assert!(before.len() > 50);

    let snap = dir.join("auto.db");
    db.backup_to(&snap).unwrap();

    // A bad write job after the backup: edits, deletes and an extra row.
    db.write(|tx| {
        tx.execute(
            "UPDATE track SET title = 'Broken', bpm = 1 WHERE id <= 10",
            [],
        )?;
        tx.execute("DELETE FROM playlist_track", [])?;
        tx.execute("DELETE FROM track WHERE id > 40", [])?;
        tx.execute(
            "INSERT INTO track (id, path, path_lc, date_added, date_modified)
             VALUES (99, '/x.mp3', '/x.mp3', 0, 0)",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    assert_ne!(dump(&db), before);

    db.restore_from(&snap).unwrap();
    assert_eq!(dump(&db), before, "restore must be row-identical");
    // The library stays writable and healthy afterwards.
    db.write(|tx| {
        tx.execute("UPDATE track SET title = 'ok' WHERE id = 1", [])?;
        Ok(())
    })
    .unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}
