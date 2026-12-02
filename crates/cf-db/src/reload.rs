//! Reload tags from file (LIB-19): writes the values a re-read of the files produced. One undo
//! step per field (the batch label names the field) plus one for existence and duration. The
//! reading itself (roots, drive remap, lofty) is done by the caller.

use serde_json::Value as Json;

use crate::{
    Db, DbError, Result,
    edit::MAX_EDIT_TRACKS,
    history::{Batch, FieldSource, LockPolicy, TrackField, Written},
};

/// Undo label of one reloaded field: this key, `:`, then the column (`history.reloadTags:genre`).
pub const RELOAD_LABEL: &str = "history.reloadTags";
/// Undo label of the existence and duration recheck.
pub const RELOAD_FILE_LABEL: &str = "history.reloadFile";

/// What a re-read found for one track.
#[derive(Debug, Clone)]
pub struct ReloadItem {
    pub track_id: i64,
    /// New values from the file; a field is only written when it is also in `fields`. A key
    /// reload passes all three key notations.
    pub values: Vec<(TrackField, Json)>,
    /// Whether the file was found.
    pub exists: bool,
    /// Duration read from the file, when it could be read.
    pub duration_ms: Option<i64>,
}

/// Result of [`Db::apply_reload`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct ReloadReport {
    /// Field values written.
    pub changed_fields: u32,
    /// Values skipped because their field is locked.
    pub locked_skipped: u32,
    /// Tracks whose file was not found.
    pub missing: u32,
}

impl Db {
    /// Writes the reload results: one batch per chosen field (source `file`, locks respected),
    /// then one for `missing` and `duration_ms`. Batches that change nothing leave no history.
    pub fn apply_reload(
        &self,
        items: &[ReloadItem],
        fields: &[TrackField],
        now_ms: i64,
    ) -> Result<ReloadReport> {
        if items.len() > MAX_EDIT_TRACKS || fields.len() > 64 {
            return Err(DbError::Invalid("too many tracks"));
        }
        // Key notations share a batch (and a lock); duplicates collapse.
        let mut groups: Vec<TrackField> = Vec::new();
        for f in fields {
            if matches!(
                f,
                TrackField::Path
                    | TrackField::Missing
                    | TrackField::Incoming
                    | TrackField::DateAdded
                    | TrackField::DateArchived
                    | TrackField::PlayCount
            ) {
                return Err(DbError::Invalid("field can't be reloaded"));
            }
            if !groups.contains(&f.lock_key()) {
                groups.push(f.lock_key());
            }
        }
        self.write(|tx| {
            let mut report = ReloadReport::default();
            for group in groups {
                let label = format!("{RELOAD_LABEL}:{}", group.column());
                let batch =
                    Batch::begin_as(tx, &label, now_ms, FieldSource::File, LockPolicy::Respect)?;
                let mut changed = 0u32;
                for item in items {
                    for (f, v) in &item.values {
                        if f.lock_key() != group || !fields.contains(f) {
                            continue;
                        }
                        match batch.set_track_field(tx, item.track_id, *f, v, now_ms)? {
                            Written::Changed => changed += 1,
                            Written::Locked => report.locked_skipped += 1,
                            Written::Unchanged => {}
                        }
                    }
                }
                report.changed_fields += changed;
                if changed == 0 {
                    tx.execute("DELETE FROM edit_batch WHERE id = ?1", [batch.id()])?;
                }
            }
            let batch = Batch::begin_as(
                tx,
                RELOAD_FILE_LABEL,
                now_ms,
                FieldSource::File,
                LockPolicy::Respect,
            )?;
            let mut changed = 0u32;
            for item in items {
                if !item.exists {
                    report.missing += 1;
                }
                let missing = Json::from(i64::from(!item.exists));
                changed += u32::from(
                    batch.set_track_field(
                        tx,
                        item.track_id,
                        TrackField::Missing,
                        &missing,
                        now_ms,
                    )? == Written::Changed,
                );
                if let Some(ms) = item.duration_ms.filter(|_| item.exists) {
                    changed += u32::from(
                        batch.set_track_field(
                            tx,
                            item.track_id,
                            TrackField::DurationMs,
                            &Json::from(ms),
                            now_ms,
                        )? == Written::Changed,
                    );
                }
            }
            if changed == 0 {
                tx.execute("DELETE FROM edit_batch WHERE id = ?1", [batch.id()])?;
            }
            Ok(report)
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // tests
mod tests {
    use super::*;

    #[test]
    fn reload_writes_one_batch_per_field_and_skips_locked() {
        let path = std::env::temp_dir().join(format!("cf-db-reload-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let db = Db::open(&path).unwrap();
        db.write(|tx| {
            tx.execute(
                "INSERT INTO track (id, path, path_lc, title, genre, date_added, date_modified)
                 VALUES (1, '/m/a.mp3', '/m/a.mp3', 'Old', 'House', 0, 0)",
                [],
            )?;
            Ok(())
        })
        .unwrap();
        db.set_fields_locked(&[1], &[TrackField::Genre], true, 1)
            .unwrap();
        let item = ReloadItem {
            track_id: 1,
            values: vec![
                (TrackField::Title, Json::from("New")),
                (TrackField::Genre, Json::from("Techno")),
            ],
            exists: true,
            duration_ms: None,
        };
        let report = db
            .apply_reload(&[item], &[TrackField::Title, TrackField::Genre], 2)
            .unwrap();
        assert_eq!(
            report,
            ReloadReport {
                changed_fields: 1,
                locked_skipped: 1,
                missing: 0
            }
        );
        let h = db.history(10).unwrap();
        assert_eq!(h[0].label, "history.reloadTags:title");
        assert_eq!(h[0].changes, 1);
    }
}
