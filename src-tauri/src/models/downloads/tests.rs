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
            .flatten()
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

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("neuraloc-download-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(root.join("models/llm")).unwrap();
        Self(root)
    }

    fn open(&self) -> (Downloads, Arc<ModelService>) {
        let db = Arc::new(Database::open(&self.0.join("test.db")).unwrap());
        (
            Downloads::new(&self.0, db.clone()).unwrap(),
            Arc::new(ModelService::new(db)),
        )
    }

    fn asset(&self) -> (Entry, Vec<u8>) {
        let path = self.0.join("sample.gguf");
        super::super::gguf::write_test_gguf(&path);
        let bytes = fs::read(path).unwrap();
        let mut entry = catalog::asset(ID).unwrap();
        entry.size_bytes = bytes.len() as u64;
        entry.sha256 = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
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
    for id in [ID, "../bad", "https://example.org"] {
        assert!(service
            .start(id, false, &settings, models.clone(), |_| {})
            .await
            .is_err());
    }
    assert!(service.list().unwrap().is_empty());
    assert_eq!(fs::read_dir(dir.0.join("models/llm")).unwrap().count(), 0);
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
