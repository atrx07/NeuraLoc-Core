use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use chrono::Utc;
use parking_lot::Mutex;
use uuid::Uuid;

use crate::{
    errors::{AppError, AppResult},
    hardware::{HardwareService, HardwareSnapshot},
    storage::Database,
};

use super::{
    fit::estimate_cpu_fit,
    gguf::inspect_gguf,
    image::{self, ImageCheckpoint},
    image_fit::{ImagePreflight, ImageRequest},
    path_grants::{GrantedModelFile, PathGrantService},
    repository::ModelRepository,
    types::{
        ChatRole, ImportModelOutcome, ModelFitEstimate, ModelRecord, ModelScanIssue,
        ModelScanProgress, ModelScanSummary, ScanModelFolderRequest, ScanPhase, VerificationState,
    },
};

const MAX_SCAN_DEPTH: usize = 32;
const MAX_SCAN_FILES: usize = 100_000;
const MAX_REPORTED_ISSUES: usize = 100;

pub struct ModelService {
    image_operation: Mutex<()>,
    repository: ModelRepository,
    scans: Mutex<HashMap<String, Arc<AtomicBool>>>,
}

impl ModelService {
    pub fn new(database: Arc<Database>) -> Self {
        Self {
            image_operation: Mutex::new(()),
            repository: ModelRepository::new(database),
            scans: Mutex::new(HashMap::new()),
        }
    }

    pub fn list(&self) -> AppResult<Vec<ModelRecord>> {
        self.repository.list()
    }

    pub fn list_images(&self) -> AppResult<Vec<ImageCheckpoint>> {
        self.repository.images()
    }

    pub fn import_image(&self, path: &str) -> AppResult<String> {
        self.index_image(path, None)
    }

    pub(super) fn index_image(
        &self,
        path: &str,
        verified_digest: Option<&str>,
    ) -> AppResult<String> {
        let _guard = self.image_operation.lock();
        let file = PathGrantService::image_file(path)?;
        let existing = self.repository.image_id(&file)?;
        if let Some(id) = existing.as_deref() {
            if Path::new(&self.repository.image_path(id)?) != file.canonical_path {
                return Err(AppError::Conflict(
                    "This checkpoint is already indexed under another path.".into(),
                ));
            }
        }
        let result = self.inspect_image(path, existing.as_deref(), verified_digest);
        if let (Some(id), Err(error @ AppError::InvalidImage(_))) = (existing, &result) {
            self.repository.mark_image_error(
                &id,
                VerificationState::Invalid,
                &error.to_string(),
            )?;
        }
        result
    }

    fn inspect_image(
        &self,
        path: &str,
        id: Option<&str>,
        verified_digest: Option<&str>,
    ) -> AppResult<String> {
        let (file, inspection) = Self::read_image(path)?;
        self.repository
            .save_image(&file, inspection, id, verified_digest)
    }

    fn read_image(path: &str) -> AppResult<(GrantedModelFile, image::Inspection)> {
        let file = PathGrantService::image_file(path)?;
        let inspection = image::inspect(&file)?;
        let after = PathGrantService::image_file(path)?;
        if after.canonical_path != file.canonical_path
            || after.file_identity != file.file_identity
            || after.modified_at_unix_ms != file.modified_at_unix_ms
            || after.size_bytes != file.size_bytes
        {
            return Err(AppError::Conflict(
                "Image file changed during inspection.".into(),
            ));
        }
        Ok((file, inspection))
    }

    pub fn preflight_image(&self, request: &ImageRequest) -> AppResult<ImagePreflight> {
        self.check_image(request).map(|(_, report)| report)
    }

    pub fn admit_image(
        &self,
        request: &ImageRequest,
    ) -> AppResult<(GrantedModelFile, ImagePreflight)> {
        let (file, report) = self.check_image(request)?;
        if report.fit == crate::scheduler::resource_policy::FitLabel::NotRecommended {
            return Err(AppError::Engine("Insufficient available RAM after the system reserve. Run Check RAM again to see the current options.".into()));
        }
        Ok((file, report))
    }

    fn check_image(&self, request: &ImageRequest) -> AppResult<(GrantedModelFile, ImagePreflight)> {
        request.validate()?;
        let _guard = self.image_operation.lock();
        let path = self.repository.image_path(&request.model_id)?;
        let (file, inspection) = Self::read_image(&path).map_err(|error| match error {
            AppError::Io(_) => {
                AppError::InvalidImage("Cannot read this file. Recheck the checkpoint.".into())
            }
            other => other,
        })?;
        self.repository
            .check_image_identity(&request.model_id, &file, &inspection)?;
        let report = request.estimate(
            &inspection,
            file.size_bytes,
            &HardwareService::live_memory(),
        )?;
        Ok((file, report))
    }

    pub fn recheck_image(&self, id: &str) -> AppResult<()> {
        let _guard = self.image_operation.lock();
        let path = self.repository.image_path(id)?;
        match self.inspect_image(&path, Some(id), None) {
            Ok(_) => Ok(()),
            Err(
                error @ (AppError::InvalidImage(_) | AppError::InvalidPath(_) | AppError::Io(_)),
            ) => {
                let state = if matches!(&error, AppError::Io(e) if e.kind() == std::io::ErrorKind::NotFound)
                {
                    VerificationState::Missing
                } else {
                    VerificationState::Invalid
                };
                self.repository
                    .mark_image_error(id, state, &error.to_string())
            }
            Err(error) => Err(error),
        }
    }

    pub fn remove_image(&self, id: &str) -> AppResult<()> {
        self.repository.remove_image(id)
    }

    pub fn record_cpu_load(&self, model: &ModelRecord, elapsed_ms: u64) -> AppResult<()> {
        self.repository.record_cpu_load(model, elapsed_ms)
    }

    pub fn list_fit_estimates(
        &self,
        hardware: &HardwareSnapshot,
    ) -> AppResult<Vec<ModelFitEstimate>> {
        Ok(self
            .repository
            .list()?
            .into_iter()
            .filter(|model| model.verification_state == VerificationState::Ready)
            .filter(|model| model.chat_role.load_block().is_none())
            .map(|model| estimate_cpu_fit(&model, hardware))
            .collect())
    }

    pub fn import_model(&self, path: &str) -> AppResult<ImportModelOutcome> {
        let granted = PathGrantService::model_file(path)?;
        self.index(granted, None)
    }

    pub(super) fn index(
        &self,
        granted: GrantedModelFile,
        verified_digest: Option<String>,
    ) -> AppResult<ImportModelOutcome> {
        let existing = self
            .repository
            .find_existing(&granted.canonical_path, granted.file_identity.as_deref())?;
        let already_indexed = existing.is_some();
        let now = Utc::now().to_rfc3339();
        let mut model = existing.unwrap_or_else(|| ModelRecord {
            id: Uuid::new_v4().to_string(),
            kind: "llm".into(),
            display_name: granted.display_name.clone(),
            family: None,
            format: "gguf".into(),
            path: granted.canonical_path.to_string_lossy().into_owned(),
            size_bytes: granted.size_bytes,
            sha256: None,
            verification_state: VerificationState::MetadataPending,
            verification_error: None,
            gguf_metadata: None,
            chat_role: ChatRole::Unconfirmed,
            last_cpu_load_ms: None,
            modified_at_unix_ms: granted.modified_at_unix_ms,
            imported_at: now.clone(),
            last_verified_at: None,
            file_identity: granted.file_identity.clone(),
        });

        apply_inspection(&mut model, &granted, now);
        if let Some(digest) = verified_digest {
            if model.verification_state != VerificationState::Ready {
                return Err(AppError::InvalidModel(
                    "Downloaded GGUF failed inspection.".into(),
                ));
            }
            model.sha256 = Some(digest);
        }
        if already_indexed {
            self.repository.update_verification(&model)?;
        } else {
            self.repository.insert(&model)?;
        }
        Ok(ImportModelOutcome {
            model,
            already_indexed,
        })
    }

    pub fn reverify(&self, model_id: &str) -> AppResult<ModelRecord> {
        let mut model = self
            .repository
            .get(model_id)?
            .ok_or_else(|| AppError::ModelNotFound(model_id.into()))?;
        let now = Utc::now().to_rfc3339();
        if !Path::new(&model.path).exists() {
            model.verification_state = VerificationState::Missing;
            model.sha256 = None;
            model.last_cpu_load_ms = None;
            model.verification_error =
                Some("The indexed file no longer exists at this path.".into());
            model.last_verified_at = Some(now);
            self.repository.update_verification(&model)?;
            return Ok(model);
        }

        match PathGrantService::model_file(&model.path) {
            Ok(granted) => apply_inspection(&mut model, &granted, now),
            Err(error) => {
                model.verification_state = VerificationState::Invalid;
                model.sha256 = None;
                model.verification_error = Some(error.to_string());
                model.gguf_metadata = None;
                model.chat_role = ChatRole::Unconfirmed;
                model.last_cpu_load_ms = None;
                model.last_verified_at = Some(now);
            }
        }
        self.repository.update_verification(&model)?;
        Ok(model)
    }

    pub fn remove_record(&self, model_id: &str) -> AppResult<()> {
        if self.repository.remove_record(model_id)? {
            Ok(())
        } else {
            Err(AppError::ModelNotFound(model_id.into()))
        }
    }

    pub fn cancel_scan(&self, scan_id: &str) -> bool {
        let scans = self.scans.lock();
        if let Some(cancelled) = scans.get(scan_id) {
            cancelled.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    }

    pub fn scan_folder<F>(
        &self,
        request: ScanModelFolderRequest,
        mut on_progress: F,
    ) -> AppResult<ModelScanSummary>
    where
        F: FnMut(ModelScanProgress),
    {
        Uuid::parse_str(&request.scan_id)
            .map_err(|_| AppError::Operation("the scan ID is invalid".into()))?;
        let cancelled = Arc::new(AtomicBool::new(false));
        {
            let mut scans = self.scans.lock();
            if scans.contains_key(&request.scan_id) {
                return Err(AppError::Operation(
                    "a scan with this ID is already running".into(),
                ));
            }
            scans.insert(request.scan_id.clone(), Arc::clone(&cancelled));
        }

        let result = self.scan_folder_inner(&request, &cancelled, &mut on_progress);
        self.scans.lock().remove(&request.scan_id);
        result
    }

    fn scan_folder_inner<F>(
        &self,
        request: &ScanModelFolderRequest,
        cancelled: &AtomicBool,
        on_progress: &mut F,
    ) -> AppResult<ModelScanSummary>
    where
        F: FnMut(ModelScanProgress),
    {
        let root = PathGrantService::folder(&request.path)?;
        let mut files = Vec::new();
        let mut pending = VecDeque::from([(root, 0_usize)]);
        let mut summary = ModelScanSummary {
            scan_id: request.scan_id.clone(),
            discovered: 0,
            processed: 0,
            imported: 0,
            duplicates: 0,
            invalid: 0,
            cancelled: false,
            issues: Vec::new(),
        };

        while let Some((folder, depth)) = pending.pop_front() {
            if cancelled.load(Ordering::Relaxed) {
                summary.cancelled = true;
                break;
            }
            if depth > MAX_SCAN_DEPTH {
                return Err(AppError::InvalidPath(format!(
                    "folder nesting exceeds the {MAX_SCAN_DEPTH}-level scan limit"
                )));
            }
            let mut entries = std::fs::read_dir(&folder)?.collect::<Result<Vec<_>, _>>()?;
            entries.sort_by_key(|entry| entry.path());
            for entry in entries {
                if cancelled.load(Ordering::Relaxed) {
                    summary.cancelled = true;
                    break;
                }
                let file_type = entry.file_type()?;
                if file_type.is_symlink() {
                    continue;
                }
                let path = entry.path();
                if file_type.is_dir() {
                    pending.push_back((path, depth + 1));
                } else if file_type.is_file() && has_gguf_extension(&path) {
                    if files.len() >= MAX_SCAN_FILES {
                        return Err(AppError::Operation(format!(
                            "the scan exceeds the {MAX_SCAN_FILES}-file safety limit"
                        )));
                    }
                    files.push(path.clone());
                    summary.discovered = files.len();
                    on_progress(progress_for(
                        &summary,
                        ScanPhase::Discovering,
                        Some(path.to_string_lossy().into_owned()),
                    ));
                }
            }
        }

        if !summary.cancelled {
            for path in files {
                if cancelled.load(Ordering::Relaxed) {
                    summary.cancelled = true;
                    break;
                }
                let path_text = path.to_string_lossy().into_owned();
                match self.import_model(&path_text) {
                    Ok(outcome) => {
                        if outcome.already_indexed {
                            summary.duplicates += 1;
                        } else if outcome.model.verification_state == VerificationState::Ready {
                            summary.imported += 1;
                        }
                        if outcome.model.verification_state == VerificationState::Invalid {
                            summary.invalid += 1;
                            if summary.issues.len() < MAX_REPORTED_ISSUES {
                                summary.issues.push(ModelScanIssue {
                                    path: path_text.clone(),
                                    message: outcome
                                        .model
                                        .verification_error
                                        .unwrap_or_else(|| "GGUF verification failed".into()),
                                });
                            }
                        }
                    }
                    Err(error) => {
                        summary.invalid += 1;
                        if summary.issues.len() < MAX_REPORTED_ISSUES {
                            summary.issues.push(ModelScanIssue {
                                path: path_text.clone(),
                                message: error.to_string(),
                            });
                        }
                    }
                }
                summary.processed += 1;
                on_progress(progress_for(
                    &summary,
                    ScanPhase::Importing,
                    Some(path_text),
                ));
            }
        }

        on_progress(progress_for(&summary, ScanPhase::Complete, None));
        Ok(summary)
    }
}

fn apply_inspection(model: &mut ModelRecord, granted: &GrantedModelFile, verified_at: String) {
    if model.size_bytes != granted.size_bytes
        || model.modified_at_unix_ms != granted.modified_at_unix_ms
        || model.file_identity != granted.file_identity
    {
        model.sha256 = None;
        model.last_cpu_load_ms = None;
    }
    model.path = granted.canonical_path.to_string_lossy().into_owned();
    model.size_bytes = granted.size_bytes;
    model.modified_at_unix_ms = granted.modified_at_unix_ms;
    model.file_identity = granted.file_identity.clone();
    model.last_verified_at = Some(verified_at);
    match inspect_gguf(&granted.canonical_path) {
        Ok(metadata) => {
            model.display_name = metadata
                .name
                .as_ref()
                .filter(|value| !value.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| granted.display_name.clone());
            model.family = metadata.architecture.clone();
            model.chat_role = metadata.chat_role();
            model.gguf_metadata = Some(metadata);
            model.verification_state = VerificationState::Ready;
            model.verification_error = None;
        }
        Err(error) => {
            model.display_name = granted.display_name.clone();
            model.family = None;
            model.gguf_metadata = None;
            model.chat_role = ChatRole::Unconfirmed;
            model.last_cpu_load_ms = None;
            model.verification_state = VerificationState::Invalid;
            model.sha256 = None;
            model.verification_error = Some(error.to_string());
        }
    }
}

fn has_gguf_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|value| value.to_str())
        .map(|value| value.eq_ignore_ascii_case("gguf"))
        .unwrap_or(false)
}

fn progress_for(
    summary: &ModelScanSummary,
    phase: ScanPhase,
    current_path: Option<String>,
) -> ModelScanProgress {
    ModelScanProgress {
        scan_id: summary.scan_id.clone(),
        phase,
        current_path,
        discovered: summary.discovered,
        processed: summary.processed,
        imported: summary.imported,
        duplicates: summary.duplicates,
        invalid: summary.invalid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::gguf::write_test_gguf;

    struct TestDirectory(std::path::PathBuf);

    impl TestDirectory {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("neuraloc-model-test-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn new_service(directory: &TestDirectory) -> ModelService {
        let database = Arc::new(Database::open(&directory.0.join("test.db")).unwrap());
        ModelService::new(database)
    }

    #[test]
    fn preflight_rejects_replaced_files_until_explicit_recheck() {
        let directory = TestDirectory::new();
        let service = new_service(&directory);
        let path = directory.0.join("test.safetensors");
        let (prefix, size) = image::fixture(false);
        std::fs::write(&path, prefix).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(size)
            .unwrap();
        let id = service.import_image(path.to_str().unwrap()).unwrap();
        let request: ImageRequest = serde_json::from_value(serde_json::json!({
            "modelId":id, "prompt":"mountains", "negativePrompt":"", "width":512,
            "height":512,"steps":20,"cfgScale":7.5,"seed":0
        }))
        .unwrap();
        service.preflight_image(&request).unwrap();
        let original = directory.0.join("original.safetensors");
        std::fs::rename(&path, &original).unwrap();
        assert!(service.preflight_image(&request).is_err());
        std::fs::copy(&original, &path).unwrap();
        assert!(matches!(
            service.preflight_image(&request),
            Err(AppError::Conflict(_))
        ));
        service.recheck_image(&id).unwrap();
        service.preflight_image(&request).unwrap();
        service.remove_image(&id).unwrap();
        assert!(matches!(
            service.preflight_image(&request),
            Err(AppError::ModelNotFound(_))
        ));
    }

    #[test]
    fn image_library_is_durable_and_isolated_from_chat() {
        let directory = TestDirectory::new();
        let service = new_service(&directory);
        let path = directory.0.join("local.SAFETENSORS");
        let raw = path.to_str().unwrap();
        let gguf = directory.0.join("language.gguf");
        write_test_gguf(&gguf);
        assert!(service.import_image(gguf.to_str().unwrap()).is_err());
        let language = service.import_model(gguf.to_str().unwrap()).unwrap().model;
        assert!(service.recheck_image(&language.id).is_err());
        assert!(service.remove_image(&language.id).is_err());
        let write = |xl| {
            let (prefix, len) = image::fixture(xl);
            std::fs::write(&path, prefix).unwrap();
            std::fs::OpenOptions::new()
                .write(true)
                .open(&path)
                .unwrap()
                .set_len(len)
                .unwrap();
        };
        write(false);
        assert!(service.import_model(raw).is_err());
        let id = service.import_image(raw).unwrap();
        assert_eq!(service.import_image(raw).unwrap(), id);
        let alias = directory.0.join("alias.safetensors");
        std::fs::hard_link(&path, &alias).unwrap();
        assert!(matches!(
            service.import_image(alias.to_str().unwrap()),
            Err(AppError::Conflict(_))
        ));
        std::fs::remove_file(alias).unwrap();
        assert!(service.remove_record(&id).is_err());
        assert!(service.reverify(&id).is_err());
        drop(service);
        let service = new_service(&directory);
        let models = service.list().unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].id, language.id);
        let images = service.list_images().unwrap();
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].display_name, "local");
        assert_eq!(images[0].family, "SD 1.x");
        std::fs::write(&path, b"damaged").unwrap();
        assert!(service.import_image(raw).is_err());
        assert_eq!(
            service.list_images().unwrap()[0].verification_state,
            VerificationState::Invalid
        );
        std::fs::remove_file(&path).unwrap();
        service.recheck_image(&id).unwrap();
        assert_eq!(
            service.list_images().unwrap()[0].verification_state,
            VerificationState::Missing
        );
        std::fs::write(&path, b"not a model").unwrap();
        service.recheck_image(&id).unwrap();
        assert_eq!(
            service.list_images().unwrap()[0].verification_state,
            VerificationState::Invalid
        );
        write(true);
        service.recheck_image(&id).unwrap();
        let image = service.list_images().unwrap().pop().unwrap();
        assert_eq!(image.family, "SDXL base");
        assert_eq!(image.verification_state, VerificationState::Ready);
        assert_eq!(image.tensor_count, 5);
        service.remove_image(&id).unwrap();
        assert!(path.exists() && service.list_images().unwrap().is_empty());
    }

    #[test]
    fn classifies_projection_and_adapter_files_without_guessing_from_filenames() {
        use crate::models::gguf::write_typed_gguf;

        let directory = TestDirectory::new();
        let path = directory.0.join("mmproj.gguf");
        let service = new_service(&directory);
        for (kind, architecture, role, blocked) in [
            ("model", "clip", ChatRole::Projector, true),
            ("mmproj", "unknown", ChatRole::Projector, true),
            ("adapter", "qwen3vl", ChatRole::Adapter, true),
            ("model", "qwen3vl", ChatRole::Vision, false),
            ("model", "unknown", ChatRole::Unconfirmed, false),
        ] {
            write_typed_gguf(&path, kind, architecture);
            let imported = service.import_model(path.to_str().unwrap()).unwrap();
            assert_eq!(imported.model.chat_role, role);
            let stored = service.list().unwrap().pop().unwrap();
            assert_eq!(stored.chat_role, role);
            assert_eq!(stored.chat_role.load_block().is_some(), blocked);
        }
    }

    #[test]
    fn ignores_load_samples_from_another_build_or_context() {
        let directory = TestDirectory::new();
        let path = directory.0.join("load.gguf");
        write_test_gguf(&path);
        let database = Arc::new(Database::open(&directory.0.join("test.db")).unwrap());
        let service = ModelService::new(Arc::clone(&database));
        let model = service.import_model(path.to_str().unwrap()).unwrap().model;
        for (package, context) in [
            ("other", model.cpu_context_size()),
            (crate::engine_packages::LLAMA_CPP_CPU_PACKAGE_ID, 512),
        ] {
            let sample = serde_json::json!({
                "cpuLoad": {"packageId": package, "contextSize": context, "elapsedMs": 500}
            });
            database
                .connection()
                .execute(
                    "UPDATE models SET compatibility_json = ?1 WHERE id = ?2",
                    rusqlite::params![sample.to_string(), model.id],
                )
                .unwrap();
            assert_eq!(service.list().unwrap()[0].last_cpu_load_ms, None);
        }
    }

    #[test]
    fn remembers_only_matching_cpu_loads_and_ignores_late_writes() {
        let directory = TestDirectory::new();
        let path = directory.0.join("load.gguf");
        write_test_gguf(&path);
        let service = new_service(&directory);
        let model = service.import_model(path.to_str().unwrap()).unwrap().model;
        assert_eq!(model.last_cpu_load_ms, None);
        service.record_cpu_load(&model, 1250).unwrap();
        drop(service);
        let service = new_service(&directory);
        assert_eq!(
            service.reverify(&model.id).unwrap().last_cpu_load_ms,
            Some(1250)
        );
        service.record_cpu_load(&model, 900).unwrap();
        assert_eq!(service.list().unwrap()[0].last_cpu_load_ms, Some(900));
        let mut bytes = std::fs::read(&path).unwrap();
        bytes.push(0);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(service.reverify(&model.id).unwrap().last_cpu_load_ms, None);
        service.record_cpu_load(&model, 999).unwrap();
        assert_eq!(service.list().unwrap()[0].last_cpu_load_ms, None);
    }

    #[test]
    fn imports_persists_and_reverifies_models() {
        let directory = TestDirectory::new();
        let model_path = directory.0.join("model.gguf");
        write_test_gguf(&model_path);
        let service = new_service(&directory);

        let imported = service.import_model(model_path.to_str().unwrap()).unwrap();
        assert!(!imported.already_indexed);
        assert_eq!(imported.model.verification_state, VerificationState::Ready);
        assert_eq!(service.list().unwrap().len(), 1);

        drop(service);
        assert_eq!(new_service(&directory).list().unwrap().len(), 1);
    }

    #[test]
    fn deduplicates_hard_links_by_file_identity() {
        let directory = TestDirectory::new();
        let first = directory.0.join("first.gguf");
        let second = directory.0.join("second.gguf");
        write_test_gguf(&first);
        std::fs::hard_link(&first, &second).unwrap();
        let service = new_service(&directory);

        let first_outcome = service.import_model(first.to_str().unwrap()).unwrap();
        let second_outcome = service.import_model(second.to_str().unwrap()).unwrap();
        assert!(second_outcome.already_indexed);
        assert_eq!(first_outcome.model.id, second_outcome.model.id);
        assert!(second_outcome.model.path.ends_with("second.gguf"));
        assert_eq!(service.list().unwrap().len(), 1);
    }

    #[test]
    fn records_malformed_and_missing_models_without_deleting_metadata() {
        let directory = TestDirectory::new();
        let model_path = directory.0.join("broken.gguf");
        std::fs::write(&model_path, b"not a gguf").unwrap();
        let service = new_service(&directory);
        let imported = service.import_model(model_path.to_str().unwrap()).unwrap();
        assert_eq!(
            imported.model.verification_state,
            VerificationState::Invalid
        );

        write_test_gguf(&model_path);
        let ready = service.reverify(&imported.model.id).unwrap();
        assert_eq!(ready.verification_state, VerificationState::Ready);
        std::fs::remove_file(&model_path).unwrap();
        let missing = service.reverify(&imported.model.id).unwrap();
        assert_eq!(missing.verification_state, VerificationState::Missing);
        assert!(missing.gguf_metadata.is_some());
    }

    #[test]
    fn folder_scans_can_be_cancelled() {
        let directory = TestDirectory::new();
        write_test_gguf(&directory.0.join("one.gguf"));
        write_test_gguf(&directory.0.join("two.gguf"));
        let service = new_service(&directory);
        let scan_id = Uuid::new_v4().to_string();
        let request = ScanModelFolderRequest {
            scan_id: scan_id.clone(),
            path: directory.0.to_string_lossy().into_owned(),
        };
        let summary = service
            .scan_folder(request, |progress| {
                if progress.discovered == 1 {
                    service.cancel_scan(&scan_id);
                }
            })
            .unwrap();
        assert!(summary.cancelled);
        assert!(summary.discovered <= 1);
    }
}
