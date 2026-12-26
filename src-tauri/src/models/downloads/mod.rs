mod files;
mod http;
mod repository;
#[cfg(test)]
mod tests;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use parking_lot::Mutex;
use serde::Serialize;
use tokio::{io::AsyncWriteExt, sync::oneshot};

use self::repository::Repository;
use super::ModelService;
use crate::{
    catalog::{self, Asset},
    errors::{AppError, AppResult},
    settings::SettingsService,
    storage::Database,
};

#[derive(Clone, Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub catalog_id: String,
    pub total_bytes: u64,
    pub received_bytes: u64,
    pub state: String,
    pub error: Option<String>,
    pub can_discard: bool,
}

#[derive(Clone)]
struct Transfer {
    entry: Asset,
    partial: PathBuf,
    destination: PathBuf,
    etag: Option<String>,
    progress: Progress,
}

impl Transfer {
    fn new(root: &Path, entry: Asset) -> AppResult<Self> {
        let dir = files::managed(root, entry.kind)?;
        Ok(Self {
            partial: dir.join(format!("{}.{}.partial", entry.file_name, entry.sha256)),
            destination: dir.join(&entry.file_name),
            etag: None,
            progress: Progress {
                catalog_id: entry.id.clone(),
                total_bytes: entry.size_bytes,
                received_bytes: 0,
                state: "queued".into(),
                error: None,
                can_discard: false,
            },
            entry,
        })
    }
}

pub struct Downloads {
    root: PathBuf,
    repository: Repository,
    active: Mutex<Option<Active>>,
}

struct Active {
    id: String,
    pause: Option<oneshot::Sender<()>>,
}

impl Downloads {
    pub fn new(root: &Path, db: Arc<Database>) -> AppResult<Self> {
        let repository = Repository(db);
        repository.recover()?;
        Ok(Self {
            root: root.to_owned(),
            repository,
            active: Mutex::default(),
        })
    }

    pub fn list(&self) -> AppResult<Vec<Progress>> {
        let mut rows = self.repository.list()?;
        for row in &mut rows {
            if !matches!(row.state.as_str(), "paused" | "failed") {
                continue;
            }
            // The last half-second progress update may predate a crash. Only
            // inspect the path derived from the verified catalog, never a path
            // read from SQLite. One unavailable asset must not hide the rest.
            if let Ok(entry) = catalog::asset(&row.catalog_id) {
                let _ = self.refresh_partial(row, entry);
            }
        }
        Ok(rows)
    }

    fn refresh_partial(&self, row: &mut Progress, entry: Asset) -> AppResult<()> {
        let job = Transfer::new(&self.root, entry)?;
        if self
            .repository
            .previous(&job)?
            .is_some_and(|p| p.inactive())
            && !files::exists(&job.destination)?
        {
            row.received_bytes = files::open_partial(&job.partial, false)?
                .map_or(Ok(0), |f| f.metadata().map(|m| m.len()))?;
            row.can_discard = true;
        }
        Ok(())
    }

    pub async fn discard<F: std::future::Future<Output = bool>>(
        &self,
        id: &str,
        confirm: impl FnOnce(String, u64) -> F,
    ) -> AppResult<bool> {
        let job = Transfer::new(&self.root, catalog::asset(id)?)?;
        let inactive = || {
            let guard = self.active.lock();
            if guard.is_some() || files::exists(&job.destination)? {
                return Err(AppError::Conflict(
                    "Only unfinished, inactive downloads can be discarded.".into(),
                ));
            }
            Ok(guard)
        };
        let (saved, partial) = {
            let _guard = inactive()?;
            let saved = self
                .repository
                .previous(&job)?
                .filter(|prior| prior.inactive())
                .ok_or_else(|| {
                    AppError::Conflict("No matching paused or failed download.".into())
                })?;
            (saved, files::open_partial(&job.partial, true)?)
        };
        // Keep the file handle, but no mutex or database transaction, across
        // the native prompt. Recheck the transfer before committing.
        let bytes = partial
            .as_ref()
            .map_or(Ok(0), |f| f.metadata().map(|m| m.len()))?;
        if !confirm(job.entry.file_name.clone(), bytes).await {
            return Ok(false);
        }
        let _guard = inactive()?;
        self.repository.discard(&job, &saved, || {
            files::discard_partial(&job.partial, partial)
        })?;
        Ok(true)
    }

    pub fn pause(&self, id: Option<&str>) -> bool {
        let mut active = self.active.lock();
        if let Some(job) = active.as_mut() {
            if id.is_none_or(|id| job.id == id) {
                return job.pause.take().is_some_and(|tx| tx.send(()).is_ok());
            }
        }
        false
    }

    pub async fn start(
        &self,
        id: &str,
        restart: bool,
        settings: &SettingsService,
        models: Arc<ModelService>,
        notify: impl Fn(&Progress),
    ) -> AppResult<Progress> {
        let entry = catalog::asset(id)?;
        let (sender, paused) = oneshot::channel();
        {
            let mut active = self.active.lock();
            if active.is_some() {
                return Err(AppError::Conflict(
                    "A model download is already active.".into(),
                ));
            }
            if !settings.get().internet_access {
                return Err(AppError::Operation(
                    "Enable Internet access in Settings before downloading a model.".into(),
                ));
            }
            *active = Some(Active {
                id: id.to_owned(),
                pause: Some(sender),
            });
        }
        let result = self.run(entry, restart, paused, models, &notify).await;
        *self.active.lock() = None;
        result
    }

    fn save(&self, job: &mut Transfer, state: &str, notify: &impl Fn(&Progress)) -> AppResult<()> {
        job.progress.state = state.to_owned();
        self.repository.save(job)?;
        if matches!(state, "paused" | "failed") {
            let _ = self.refresh_partial(&mut job.progress, job.entry.clone());
        }
        notify(&job.progress);
        Ok(())
    }

    async fn run(
        &self,
        entry: Asset,
        restart: bool,
        mut paused: oneshot::Receiver<()>,
        models: Arc<ModelService>,
        notify: &impl Fn(&Progress),
    ) -> AppResult<Progress> {
        let mut job = Transfer::new(&self.root, entry)?;
        let existing = files::exists(&job.destination)?;
        let partial = files::exists(&job.partial)?;
        if partial {
            let saved = self.repository.previous(&job)?.ok_or_else(|| {
                AppError::Conflict("An unmanaged partial file already exists.".into())
            })?;
            if restart && !existing {
                files::discard_partial(&job.partial, files::open_partial(&job.partial, true)?)?;
            } else {
                job.progress.received_bytes = job.partial.metadata()?.len();
                job.etag = saved.etag.filter(|tag| http::strong(tag));
            }
        }
        self.save(&mut job, "queued", notify)?;
        let outcome: AppResult<&str> = async {
            if !existing
                && job.progress.received_bytes != job.entry.size_bytes
                && !self
                    .receive(&mut job, notify, &mut paused, !partial || restart)
                    .await?
            {
                return Ok("paused");
            }
            self.save(&mut job, "verifying", notify)?;
            let snapshot = job.clone();
            tokio::task::spawn_blocking(move || files::install(&snapshot, &models, existing))
                .await
                .map_err(|_| AppError::Operation("Verification interrupted.".into()))??;
            job.progress.received_bytes = job.entry.size_bytes;
            Ok("completed")
        }
        .await;
        let state = match outcome {
            Ok(state) => state,
            Err(error) => {
                if !existing
                    && matches!(error, AppError::InvalidModel(_))
                    && files::exists(&job.partial)?
                {
                    std::fs::remove_file(&job.partial)?;
                    job.progress.received_bytes = 0;
                    job.etag = None;
                }
                job.progress.error = Some(error.to_string());
                "failed"
            }
        };
        self.save(&mut job, state, notify)?;
        Ok(job.progress)
    }

    async fn receive(
        &self,
        job: &mut Transfer,
        notify: &impl Fn(&Progress),
        paused: &mut oneshot::Receiver<()>,
        new: bool,
    ) -> AppResult<bool> {
        let offset = job.progress.received_bytes;
        if offset > job.entry.size_bytes || (offset > 0 && job.etag.is_none()) {
            return Err(AppError::Operation(
                "Partial file cannot be resumed. Restart the download.".into(),
            ));
        }
        files::check_space(job)?;
        let file = files::writer(&job.partial, new)?;
        if file.metadata()?.len() != offset {
            return Err(AppError::Conflict("Partial file changed.".into()));
        }
        let mut file = tokio::fs::File::from_std(file);
        let mut response = tokio::select! {
            biased;
            _ = &mut *paused => return Ok(false),
            result = http::request(&job.entry, offset, job.etag.as_deref()) => result?,
        };
        job.etag = http::validate(
            response.status(),
            response.headers(),
            job.entry.size_bytes,
            offset,
            job.etag.as_deref(),
        )?;
        self.save(job, "downloading", notify)?;
        let mut last = Instant::now();
        loop {
            let chunk = tokio::select! {
                biased;
                _ = &mut *paused => {
                    file.flush().await?;
                    file.sync_all().await?;
                    return Ok(false);
                },
                result = response.chunk() => result.map_err(|_| AppError::Operation("Model stream interrupted. Retry the download.".into()))?,
            };
            let Some(chunk) = chunk else { break };
            if chunk.len() as u64 > job.entry.size_bytes - job.progress.received_bytes {
                return Err(AppError::InvalidModel(
                    "Downloaded data exceeds catalog size.".into(),
                ));
            }
            file.write_all(&chunk).await?;
            job.progress.received_bytes += chunk.len() as u64;
            if last.elapsed() >= Duration::from_millis(500) {
                files::check_space(job)?;
                self.save(job, "downloading", notify)?;
                last = Instant::now();
            }
        }
        file.flush().await?;
        file.sync_all().await?;
        if job.progress.received_bytes != job.entry.size_bytes {
            return Err(AppError::Operation(
                "Incomplete model stream. Retry the download.".into(),
            ));
        }
        Ok(true)
    }
}
