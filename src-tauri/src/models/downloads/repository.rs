use std::sync::Arc;

use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};

use super::{Progress, Transfer};
use crate::{
    errors::{AppError, AppResult},
    storage::Database,
};

pub(super) struct Repository(pub Arc<Database>);

#[derive(PartialEq)]
pub(super) struct Saved {
    pub etag: Option<String>,
    state: String,
    updated_at: String,
}

impl Saved {
    pub fn inactive(&self) -> bool {
        matches!(self.state.as_str(), "paused" | "failed")
    }
}

impl Repository {
    pub fn recover(&self) -> AppResult<()> {
        self.0.connection().execute(
            "UPDATE downloads SET state='paused', updated_at=?1 WHERE id='model:' || catalog_entry_id
             AND state IN ('queued','downloading','verifying')", [Utc::now().to_rfc3339()])?;
        Ok(())
    }

    pub fn list(&self) -> AppResult<Vec<Progress>> {
        let db = self.0.connection();
        let mut stmt = db.prepare(
            "SELECT catalog_entry_id,total_bytes,received_bytes,state,
            json_extract(error_json,'$.message') FROM downloads
            WHERE id='model:' || catalog_entry_id ORDER BY updated_at DESC LIMIT 256",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(Progress {
                catalog_id: row.get(0)?,
                total_bytes: row.get(1)?,
                received_bytes: row.get(2)?,
                state: row.get(3)?,
                error: row.get(4)?,
                can_discard: false,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn previous(&self, job: &Transfer) -> AppResult<Option<Saved>> {
        Self::matching(&self.0.connection(), job)
    }

    fn matching(db: &Connection, job: &Transfer) -> AppResult<Option<Saved>> {
        let entry = &job.entry;
        Ok(db
            .query_row(
                "SELECT etag,state,updated_at FROM downloads WHERE id='model:' || ?1 AND catalog_entry_id=?1
              AND expected_sha256=?2 AND partial_path=?3 AND total_bytes=?4
              AND destination=?5 AND url=?6 AND state <> 'completed'",
                params![
                    entry.id,
                    entry.sha256,
                    job.partial.to_string_lossy(),
                    entry.size_bytes,
                    job.destination.to_string_lossy(),
                    entry.url,
                ],
                |row| Ok(Saved { etag: row.get(0)?, state: row.get(1)?, updated_at: row.get(2)? }),
            )
            .optional()?)
    }

    pub fn discard(
        &self,
        job: &Transfer,
        expected: &Saved,
        remove_partial: impl FnOnce() -> AppResult<()>,
    ) -> AppResult<()> {
        let mut db = self.0.connection();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !expected.inactive() || Self::matching(&tx, job)?.as_ref() != Some(expected) {
            return Err(AppError::Conflict(
                "Download changed. Check Downloads again.".into(),
            ));
        }
        tx.execute(
            "DELETE FROM downloads WHERE id='model:' || ?1",
            [&job.entry.id],
        )?;
        // If the file is locked or changed, roll back the row deletion as well.
        remove_partial()?;
        tx.commit()?;
        Ok(())
    }

    pub fn save(&self, job: &Transfer) -> AppResult<()> {
        let entry = &job.entry;
        let progress = &job.progress;
        let error = progress
            .error
            .as_ref()
            .map(|message| serde_json::json!({"message":message}).to_string());
        self.0.connection().execute(
            "INSERT INTO downloads(id,catalog_entry_id,url,destination,partial_path,expected_sha256,
             total_bytes,received_bytes,etag,state,error_json,created_at,updated_at)
             VALUES ('model:' || ?1,?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)
             ON CONFLICT(id) DO UPDATE SET url=excluded.url,destination=excluded.destination,
             partial_path=excluded.partial_path,expected_sha256=excluded.expected_sha256,
             total_bytes=excluded.total_bytes,received_bytes=excluded.received_bytes,
             etag=excluded.etag,state=excluded.state,error_json=excluded.error_json,updated_at=excluded.updated_at",
             params![entry.id,entry.url,job.destination.to_string_lossy(),job.partial.to_string_lossy(),
             entry.sha256,entry.size_bytes,progress.received_bytes,job.etag,progress.state,error,Utc::now().to_rfc3339()])?;
        Ok(())
    }
}
