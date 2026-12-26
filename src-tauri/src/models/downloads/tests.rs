use super::*;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, net::TcpListener};

const ID: &str = "qwen3-0-6b-q8-0";

#[tokio::test]
#[ignore = "downloads 640 MB from the signed Qwen3 catalog entry into a temporary library"]
async fn resumes_and_indexes_live_qwen() {
    use crate::{models::VerificationState, settings::SettingsPatch};

    let dir = Fixture::new();
    let job = Transfer::new(&dir.0, catalog::asset(ID).unwrap()).unwrap();
    assert_eq!(job.entry.size_bytes, 639_446_688);
    let offset = {
        let (downloads, models) = dir.open();
        let settings = SettingsService::load(downloads.repository.0.clone()).unwrap();
        settings
            .update(SettingsPatch {
                internet_access: Some(true),
                ..Default::default()
            })
            .unwrap();
        let paused = downloads
            .start(ID, false, &settings, models.clone(), |p| {
                if p.state == "downloading" && p.received_bytes > 0 {
                    assert!(downloads.pause(Some(ID)));
                }
            })
            .await
            .unwrap();
        assert_eq!(paused.state, "paused", "{:?}", paused.error);
        assert!((1..job.entry.size_bytes).contains(&paused.received_bytes));
        assert_eq!(job.partial.metadata().unwrap().len(), paused.received_bytes);
        assert!(downloads
            .repository
            .previous(&job)
            .unwrap()
            .and_then(|previous| previous.etag)
            .is_some());
        assert!(!job.destination.exists() && models.list().unwrap().is_empty());
        eprintln!(
            "Paused after {} bytes. Reopening the test database.",
            paused.received_bytes
        );
        paused.received_bytes
    };

    {
        let (downloads, models) = dir.open();
        let settings = SettingsService::load(downloads.repository.0.clone()).unwrap();
        assert_eq!(downloads.list().unwrap()[0].state, "paused");
        let result = downloads
            .start(ID, false, &settings, models, |p| {
                if p.state == "queued" {
                    assert_eq!(p.received_bytes, offset);
                }
                eprintln!("{}: {} / {}", p.state, p.received_bytes, p.total_bytes);
            })
            .await
            .unwrap();
        assert_eq!(result.state, "completed", "{:?}", result.error);
        assert_eq!(result.received_bytes, job.entry.size_bytes);
    }

    let (downloads, models) = dir.open();
    assert_eq!(downloads.list().unwrap()[0].state, "completed");
    assert!(!job.partial.exists());
    assert_eq!(
        job.destination.metadata().unwrap().len(),
        job.entry.size_bytes
    );
    let records = models.list().unwrap();
    assert_eq!(records.len(), 1);
    let model = &records[0];
    assert_eq!(model.verification_state, VerificationState::Ready);
    assert_eq!(model.sha256.as_ref(), Some(&job.entry.sha256));
    assert_eq!(model.size_bytes, job.entry.size_bytes);
    assert_eq!(model.chat_role.load_block(), None);
    assert_eq!(model.family.as_deref(), Some("qwen3"));
    drop((downloads, models));
    let root = dir.0.clone();
    drop(dir);
    assert!(!root.exists(), "temporary library cleanup failed");
}

struct Fixture(PathBuf);

fn fixture_digest(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("neuraloc-download-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(root.join("models/llm")).unwrap();
        fs::create_dir_all(root.join("models/image")).unwrap();
        Self(root)
    }

    fn open(&self) -> (Downloads, Arc<ModelService>) {
        let db = Arc::new(Database::open(&self.0.join("test.db")).unwrap());
        (
            Downloads::new(&self.0, db.clone()).unwrap(),
            Arc::new(ModelService::new(db)),
        )
    }

    fn asset(&self) -> (Asset, Vec<u8>) {
        let path = self.0.join("sample.gguf");
        super::super::gguf::write_test_gguf(&path);
        let bytes = fs::read(path).unwrap();
        let mut entry = catalog::asset(ID).unwrap();
        entry.size_bytes = bytes.len() as u64;
        entry.sha256 = fixture_digest(&bytes);
        (entry, bytes)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[tokio::test]
async fn denies_offline_and_unknown_assets_before_creating_jobs() {
    let dir = Fixture::new();
    let (service, models) = dir.open();
    let settings = SettingsService::load(service.repository.0.clone()).unwrap();
    for id in [ID, catalog::image::ID, "../bad", "https://example.org"] {
        assert!(service
            .start(id, false, &settings, models.clone(), |_| {})
            .await
            .is_err());
    }
    assert!(service.list().unwrap().is_empty());
    assert_eq!(fs::read_dir(dir.0.join("models/llm")).unwrap().count(), 0);
    assert_eq!(fs::read_dir(dir.0.join("models/image")).unwrap().count(), 0);
}

#[test]
fn recovery_shows_disk_progress_for_both_catalogs_without_reconnecting() {
    let dir = Fixture::new();
    let (service, _) = dir.open();
    for (id, state, count) in [
        (ID, "downloading", 2048),
        (catalog::image::ID, "failed", 512),
    ] {
        let mut job = Transfer::new(&dir.0, catalog::asset(id).unwrap()).unwrap();
        job.progress.state = state.into();
        job.progress.received_bytes = 1024;
        fs::write(&job.partial, vec![1; count]).unwrap();
        service.repository.save(&job).unwrap();
    }
    drop(service);
    let (service, _) = dir.open();
    let rows = service.list().unwrap();
    let row = |id| rows.iter().find(|p| p.catalog_id == id).unwrap();
    assert_eq!(row(ID).state, "paused");
    assert_eq!(row(ID).received_bytes, 2048);
    assert_eq!(row(catalog::image::ID).state, "failed");
    assert_eq!(row(catalog::image::ID).received_bytes, 512);
    let path = Transfer::new(&dir.0, catalog::asset(ID).unwrap())
        .unwrap()
        .partial;
    fs::remove_file(path).unwrap();
    assert_eq!(
        service
            .list()
            .unwrap()
            .iter()
            .find(|p| p.catalog_id == ID)
            .unwrap()
            .received_bytes,
        0
    );
}

#[test]
fn recovery_leaves_completed_and_mismatched_records_alone() {
    let dir = Fixture::new();
    let (service, _) = dir.open();
    for id in [ID, catalog::image::ID] {
        let mut job = Transfer::new(&dir.0, catalog::asset(id).unwrap()).unwrap();
        fs::write(&job.partial, b"unmanaged").unwrap();
        if id == ID {
            job.progress.state = "completed".into();
        } else {
            job.progress.state = "paused".into();
            job.entry.url.push_str("?changed");
        }
        job.progress.received_bytes = 123;
        service.repository.save(&job).unwrap();
    }
    let rows = service.list().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|row| row.received_bytes == 123));
    assert!(rows.iter().all(|row| !row.can_discard));
}

fn interrupted(dir: &Fixture, service: &Downloads, id: &str, state: &str) -> Transfer {
    let mut job = Transfer::new(&dir.0, catalog::asset(id).unwrap()).unwrap();
    job.progress.state = state.into();
    job.progress.received_bytes = 1;
    fs::write(&job.partial, b"synthetic").unwrap();
    service.repository.save(&job).unwrap();
    job
}

#[tokio::test]
async fn discarding_an_inactive_transfer_is_confirmed_local_and_scoped() {
    let dir = Fixture::new();
    let (service, _) = dir.open();
    let chat = interrupted(&dir, &service, ID, "paused");
    let image = interrupted(&dir, &service, catalog::image::ID, "failed");
    assert!(service.list().unwrap().iter().all(|p| p.can_discard));
    let cancel = service
        .discard(ID, |name, size| {
            assert_eq!(name, chat.entry.file_name);
            assert_eq!(size, 9);
            async { false }
        })
        .await
        .unwrap();
    assert!(!cancel);
    assert_eq!(fs::read(&chat.partial).unwrap(), b"synthetic");
    assert_eq!(service.list().unwrap().len(), 2);

    assert!(service.discard(ID, |_, _| async { true }).await.unwrap());
    assert!(!chat.partial.exists());
    assert_eq!(fs::read(&image.partial).unwrap(), b"synthetic");
    drop(service);
    let (service, models) = dir.open();
    let rows = service.list().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].catalog_id, catalog::image::ID);
    assert!(service
        .discard(catalog::image::ID, |_, _| async { true })
        .await
        .unwrap());
    assert!(!image.partial.exists());
    assert!(service.list().unwrap().is_empty());
    assert!(models.list().unwrap().is_empty() && models.list_images().unwrap().is_empty());
}

#[tokio::test]
async fn discard_refuses_active_unmanaged_linked_and_published_files_before_prompting() {
    let unexpected = |_, _| async { panic!("must not ask to delete an ineligible file") };
    let dir = Fixture::new();
    let (service, _) = dir.open();
    assert!(service.discard("../file", unexpected).await.is_err());
    let mut job = interrupted(&dir, &service, ID, "downloading");
    assert!(service.discard(ID, unexpected).await.is_err());
    for state in ["queued", "verifying", "completed"] {
        job.progress.state = state.into();
        service.repository.save(&job).unwrap();
        assert!(service.discard(ID, unexpected).await.is_err());
    }
    job.progress.state = "paused".into();
    let mut changed = job.clone();
    changed.partial = dir.0.join("other.partial");
    fs::write(&changed.partial, b"unrelated").unwrap();
    service.repository.save(&changed).unwrap();
    assert!(service.discard(ID, unexpected).await.is_err());
    service.repository.save(&job).unwrap();
    *service.active.lock() = Some(Active {
        id: ID.into(),
        pause: None,
    });
    assert!(service.discard(ID, unexpected).await.is_err());
    *service.active.lock() = None;
    let alias = dir.0.join("linked");
    fs::hard_link(&job.partial, &alias).unwrap();
    assert!(!service.list().unwrap()[0].can_discard);
    assert!(service.discard(ID, unexpected).await.is_err());
    fs::remove_file(&alias).unwrap();
    fs::write(&job.destination, b"installed").unwrap();
    assert!(!service.list().unwrap()[0].can_discard);
    assert!(service.discard(ID, unexpected).await.is_err());
    assert_eq!(fs::read(&changed.partial).unwrap(), b"unrelated");
    assert_eq!(fs::read(&job.partial).unwrap(), b"synthetic");
    assert_eq!(fs::read(&job.destination).unwrap(), b"installed");
}

#[tokio::test]
async fn discard_rechecks_the_row_and_rolls_back_if_a_file_appears_during_confirmation() {
    let dir = Fixture::new();
    let (service, _) = dir.open();
    let mut job = interrupted(&dir, &service, ID, "paused");
    let result = service
        .discard(ID, |_, _| {
            job.progress.state = "failed".into();
            service.repository.save(&job).unwrap();
            async { true }
        })
        .await;
    assert!(matches!(result, Err(AppError::Conflict(_))));
    assert_eq!(service.list().unwrap()[0].state, "failed");
    assert_eq!(fs::read(&job.partial).unwrap(), b"synthetic");
    fs::remove_file(&job.partial).unwrap();
    let result = service
        .discard(ID, |_, bytes| {
            assert_eq!(bytes, 0);
            fs::write(&job.partial, b"new transfer").unwrap();
            async { true }
        })
        .await;
    assert!(matches!(result, Err(AppError::Conflict(_))));
    assert_eq!(service.list().unwrap()[0].received_bytes, 12);
    assert_eq!(fs::read(&job.partial).unwrap(), b"new transfer");
    fs::remove_file(&job.partial).unwrap();
    assert!(service.discard(ID, |_, _| async { true }).await.unwrap());
    assert!(service.list().unwrap().is_empty());
}

#[test]
fn protects_disk_reserve_and_linked_files() {
    assert!(files::reserve(512 * 1024 * 1024, 1).is_err());
    assert!(files::reserve(512 * 1024 * 1024 + 1, 1).is_ok());
    let dir = Fixture::new();
    let path = dir.0.join("file");
    fs::write(&path, b"private").unwrap();
    let link = dir.0.join("link");
    fs::hard_link(&path, &link).unwrap();
    assert!(files::writer(&link, false).is_err());
    assert_eq!(fs::read(&path).unwrap(), b"private");
}

#[tokio::test]
async fn rejects_tamper_and_never_overwrites_existing_files() {
    let dir = Fixture::new();
    let (service, models) = dir.open();
    let (entry, mut bytes) = dir.asset();
    let job = Transfer::new(&dir.0, entry.clone()).unwrap();
    bytes[0] ^= 1;
    fs::write(&job.partial, &bytes).unwrap();
    let (_tx, rx) = oneshot::channel();
    assert!(service
        .run(entry.clone(), true, rx, models.clone(), &|_| {})
        .await
        .is_err());
    assert!(job.partial.exists());
    service.repository.save(&job).unwrap();
    let (_tx, rx) = oneshot::channel();
    let failed = service
        .run(entry.clone(), false, rx, models.clone(), &|_| {})
        .await
        .unwrap();
    assert_eq!(failed.state, "failed");
    assert!(failed.error.unwrap().contains("SHA-256"));
    assert!(!job.partial.exists() && !job.destination.exists());
    fs::write(&job.destination, b"do not replace").unwrap();
    let (_tx, rx) = oneshot::channel();
    let failed = service
        .run(entry, false, rx, models.clone(), &|_| {})
        .await
        .unwrap();
    assert_eq!(failed.state, "failed");
    assert_eq!(fs::read(&job.destination).unwrap(), b"do not replace");
    assert!(models.list().unwrap().is_empty());
}

#[tokio::test]
async fn pause_is_scoped_and_never_starts_a_request_when_already_paused() {
    let dir = Fixture::new();
    let (service, models) = dir.open();
    let (tx, rx) = oneshot::channel();
    *service.active.lock() = Some(Active {
        id: ID.to_owned(),
        pause: Some(tx),
    });
    assert!(!service.pause(Some("wrong")));
    assert!(service.pause(Some(ID)));
    let paused = service
        .run(catalog::asset(ID).unwrap(), false, rx, models, &|_| {})
        .await
        .unwrap();
    assert_eq!(paused.state, "paused");
    assert_eq!(paused.received_bytes, 0);
}

#[tokio::test]
async fn resumes_from_file_not_stale_row_and_indexes_after_verification() {
    let dir = Fixture::new();
    let (mut entry, bytes) = dir.asset();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    entry.url = format!("http://{}/model", listener.local_addr().unwrap());
    let mut job = Transfer::new(&dir.0, entry.clone()).unwrap();
    {
        let (service, _models) = dir.open();
        fs::write(&job.partial, &bytes[..12]).unwrap();
        job.progress.state = "downloading".into();
        job.progress.received_bytes = 4;
        job.etag = Some("\"test\"".into());
        service.repository.save(&job).unwrap();
    }
    let (service, models) = dir.open();
    assert_eq!(service.list().unwrap()[0].state, "paused");
    let server = std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut reader = std::io::BufReader::new(&conn);
        let mut request = String::new();
        while !request.ends_with("\r\n\r\n") {
            assert!(std::io::BufRead::read_line(&mut reader, &mut request).unwrap() > 0);
        }
        let request = request.to_lowercase();
        assert!(request.contains("range: bytes=12-"));
        assert!(request.contains("if-range: \"test\""));
        let n = bytes.len();
        write!(conn,"HTTP/1.1 206 Partial Content\r\nETag: \"test\"\r\nContent-Length: {}\r\nContent-Range: bytes 12-{}/{}\r\nConnection: close\r\n\r\n",n-12,n-1,n).unwrap();
        conn.write_all(&bytes[12..]).unwrap();
    });
    let (_tx, rx) = oneshot::channel();
    let result = service
        .run(entry.clone(), false, rx, models.clone(), &|_| {})
        .await
        .unwrap();
    assert_eq!(result.state, "completed", "{:?}", result.error);
    server.join().unwrap();
    assert!(!job.partial.exists() && job.destination.exists());
    let model = models.list().unwrap().remove(0);
    assert_eq!(model.sha256, Some(entry.sha256.clone()));
    let (_tx, rx) = oneshot::channel();
    assert_eq!(
        service
            .run(entry, false, rx, models.clone(), &|_| {})
            .await
            .unwrap()
            .state,
        "completed"
    );
    assert_eq!(models.list().unwrap().len(), 1);
    fs::write(&job.destination, b"changed").unwrap();
    assert!(models.reverify(&model.id).unwrap().sha256.is_none());
    assert!(models.list().unwrap()[0].sha256.is_none());
}

fn image_asset() -> (Asset, Vec<u8>) {
    let mut asset = catalog::asset(catalog::image::ID).unwrap();
    let (mut data, size) = super::super::image::fixture(false);
    asset.kind = catalog::AssetKind::Sd1 {
        tensor_count: 4,
        expanded_bytes: (size - data.len() as u64) * 2,
    };
    data.resize(size as usize, 0);
    asset.size_bytes = size;
    asset.sha256 = fixture_digest(&data);
    // No test using this fixture may contact the public model host.
    asset.url = "http://127.0.0.1:0/image".into();
    (asset, data)
}

#[tokio::test]
async fn pauses_and_resumes_an_image_across_restart_without_touching_chat() {
    let dir = Fixture::new();
    let (mut entry, data) = image_asset();
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    entry.url = format!("http://{}/fixture", listener.local_addr().unwrap());
    let job = Transfer::new(&dir.0, entry.clone()).unwrap();
    assert_eq!(
        job.destination.parent().unwrap(),
        dir.0.join("models/image")
    );
    let (tx, rx) = oneshot::channel();
    let partial = job.partial.clone();
    let server = std::thread::spawn(move || {
        let connect = || {
            let (conn, _) = listener.accept().unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut reader = std::io::BufReader::new(&conn);
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                assert!(std::io::BufRead::read_line(&mut reader, &mut request).unwrap() > 0);
            }
            (conn, request.to_lowercase())
        };
        let (mut first, request) = connect();
        assert!(!request.contains("range:"));
        let n = data.len();
        write!(
            first,
            "HTTP/1.1 200 OK\r\nETag: \"sd1\"\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        first.write_all(&data[..1024]).unwrap();
        let start = Instant::now();
        while partial.metadata().map(|m| m.len()).unwrap_or(0) < 1024 {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
        tx.send(()).unwrap();
        let (mut second, request) = connect();
        assert!(request.contains("range: bytes=1024-"));
        assert!(request.contains("if-range: \"sd1\""));
        write!(second, "HTTP/1.1 206 Partial Content\r\nETag: \"sd1\"\r\nContent-Length: {}\r\nContent-Range: bytes 1024-{}/{n}\r\nConnection: close\r\n\r\n",n-1024,n-1).unwrap();
        second.write_all(&data[1024..]).unwrap();
    });
    {
        let (service, models) = dir.open();
        let paused = service
            .run(entry.clone(), false, rx, models.clone(), &|_| {})
            .await
            .unwrap();
        assert_eq!(paused.state, "paused", "{:?}", paused.error);
        assert_eq!(paused.received_bytes, 1024);
        assert!(models.list_images().unwrap().is_empty());
        assert!(!job.destination.exists());
    }
    let (service, models) = dir.open();
    assert_eq!(service.list().unwrap()[0].state, "paused");
    let (_tx, rx) = oneshot::channel();
    let result = service
        .run(entry.clone(), false, rx, models.clone(), &|_| {})
        .await
        .unwrap();
    assert_eq!(result.state, "completed", "{:?}", result.error);
    server.join().unwrap();
    assert!(job.destination.exists() && !job.partial.exists());
    assert!(models.list().unwrap().is_empty());
    let model = models.list_images().unwrap().remove(0);
    assert_eq!(model.family, "SD 1.x");
    assert_eq!(model.sha256, Some(entry.sha256.clone()));
    models.recheck_image(&model.id).unwrap();
    assert_eq!(models.list_images().unwrap()[0].sha256, model.sha256);

    // Removing just the record leaves the file. Reinstall verifies it in place.
    models.remove_image(&model.id).unwrap();
    let (_tx, rx) = oneshot::channel();
    let restored = service
        .run(entry, false, rx, models.clone(), &|_| {})
        .await
        .unwrap();
    assert_eq!(restored.state, "completed");
    let restored = models.list_images().unwrap().remove(0);
    assert_eq!(restored.sha256, model.sha256);
    let (header, size) = super::super::image::fixture(true);
    fs::write(&job.destination, header).unwrap();
    fs::OpenOptions::new()
        .write(true)
        .open(&job.destination)
        .unwrap()
        .set_len(size)
        .unwrap();
    models.recheck_image(&restored.id).unwrap();
    let replaced = models.list_images().unwrap().remove(0);
    assert_eq!(replaced.family, "SDXL base");
    assert!(replaced.sha256.is_none());
}

#[tokio::test]
async fn invalid_image_downloads_cannot_publish_or_replace_a_checkpoint() {
    for failure in ["digest", "header", "layout", "collision"] {
        let dir = Fixture::new();
        let (service, models) = dir.open();
        let (mut entry, mut data) = image_asset();
        match failure {
            "header" => {
                data[0..8].fill(0);
                entry.sha256 = fixture_digest(&data);
            }
            "layout" => {
                entry.kind = catalog::AssetKind::Sd1 {
                    tensor_count: 1145,
                    expanded_bytes: 4_264_989_544,
                };
            }
            "digest" => *data.last_mut().unwrap() ^= 1,
            _ => {}
        }
        let job = Transfer::new(&dir.0, entry.clone()).unwrap();
        if failure == "collision" {
            fs::write(&job.destination, b"existing").unwrap();
        } else {
            fs::write(&job.partial, data).unwrap();
            service.repository.save(&job).unwrap();
        }
        let (_tx, rx) = oneshot::channel();
        let result = service
            .run(entry, false, rx, models.clone(), &|_| {})
            .await
            .unwrap();
        assert_eq!(result.state, "failed", "{failure}");
        assert!(models.list_images().unwrap().is_empty() && models.list().unwrap().is_empty());
        assert!(!job.partial.exists());
        if failure == "collision" {
            assert_eq!(fs::read(&job.destination).unwrap(), b"existing");
        } else {
            assert!(!job.destination.exists());
        }
    }
}
