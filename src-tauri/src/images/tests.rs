use super::*;
use crate::app_state::AppState;
use std::fs;

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!("neuraloc-image-{}", Uuid::new_v4())))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn request() -> ImageRequest {
    ImageRequest {
        model_id: Uuid::new_v4().to_string(),
        prompt: "private-text --output elsewhere".into(),
        negative_prompt: "low quality".into(),
        seed: Some(0),
        steps: 1,
        width: 256,
        height: 256,
        cfg_scale: 7.0,
    }
}

fn publish_fixture(app: &AppState, id: Uuid) -> PathBuf {
    let stage = output::Stage::new(&app.images.data, id).unwrap();
    fs::write(stage.directory.join("result.png"), output::fixture()).unwrap();
    let params = repository::ImageParameters::new(&request(), "Fixture".into(), 0);
    stage.publish(&app.database, &params).unwrap().into()
}

#[test]
fn gallery_reopens_saved_images_and_handles_missing_or_invalid_files() {
    let dir = Directory::new();
    let id = Uuid::new_v4();
    let app = AppState::new(&dir.0).unwrap();
    assert!(app.images.list(0).unwrap().items.is_empty());
    let path = publish_fixture(&app, id);
    drop(app);

    let app = AppState::new(&dir.0).unwrap();
    assert!(app.images.status().is_none());
    let page = serde_json::to_value(app.images.list(0).unwrap()).unwrap();
    assert_eq!(page["items"][0]["parameters"]["seed"], 0);
    assert_eq!(page["items"][0]["parameters"]["modelName"], "Fixture");
    assert_eq!(page["items"][0]["path"], path.to_str().unwrap());
    assert!(!page.to_string().contains("private-text"));
    for (thumbnail, side) in [(false, 256), (true, 128)] {
        let bytes = app.images.preview(id, thumbnail).unwrap();
        let reader = png::Decoder::new(bytes.as_slice()).read_info().unwrap();
        assert_eq!(reader.info().size(), (side, side));
        assert!(reader.info().uncompressed_latin1_text.is_empty());
    }
    fs::remove_file(&path).unwrap();
    assert!(matches!(
        app.images.preview(id, false),
        Err(AppError::ImageMissing)
    ));
    assert_eq!(app.images.list(0).unwrap().total, 1);
    fs::write(&path, b"broken").unwrap();
    assert!(matches!(
        app.images.preview(id, true),
        Err(AppError::ImageUnavailable)
    ));
    fs::write(&path, output::fixture()).unwrap();
    let restored = app.images.preview(id, false).unwrap();
    assert!(!String::from_utf8_lossy(&restored).contains("private-text"));
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
}

#[test]
fn gallery_rejects_redirects_linked_files_and_mismatched_records() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let id = Uuid::new_v4();
    let path = publish_fixture(&app, id);
    let outside = dir.0.join("other.png");
    fs::hard_link(&path, &outside).unwrap();
    assert!(matches!(
        app.images.preview(id, false),
        Err(AppError::ImageUnavailable)
    ));
    fs::remove_file(&outside).unwrap();
    fs::copy(&path, &outside).unwrap();
    assert!(app.images.preview(id, false).is_ok());
    for sql in [
        "UPDATE outputs SET file_path=?1",
        "UPDATE outputs SET source_job_id='other'",
        "UPDATE outputs SET metadata_json='invalid'",
        "UPDATE outputs SET metadata_json=json_set(metadata_json,'$.width',320)",
        "UPDATE outputs SET metadata_json=json_set(metadata_json,'$.height',1025)",
        "UPDATE outputs SET kind='speech'",
    ] {
        {
            let db = app.database.connection();
            db.execute_batch("SAVEPOINT change_row").unwrap();
            if sql.contains("?1") {
                db.execute(sql, [outside.to_str().unwrap()]).unwrap();
            } else {
                db.execute(sql, []).unwrap();
            }
        }
        assert!(
            matches!(
                app.images.preview(id, true),
                Err(AppError::ImageUnavailable)
            ),
            "{sql}"
        );
        let page = serde_json::to_string(&app.images.list(0).unwrap()).unwrap();
        assert!(!page.contains("other.png"));
        app.database
            .connection()
            .execute_batch("ROLLBACK TO change_row; RELEASE change_row")
            .unwrap();
    }
}

#[test]
fn gallery_pages_tied_timestamps_and_isolates_malformed_metadata() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let params = repository::ImageParameters::new(&request(), "fixture".into(), 42);
    for i in 1..=14 {
        let id = Uuid::from_u128(i);
        let path = dir
            .0
            .join("outputs")
            .join("images")
            .join(format!("{id}.png"));
        repository::insert(&app.database, id, path.to_str().unwrap(), &params).unwrap();
    }
    let db = app.database.connection();
    db.execute("UPDATE outputs SET created_at='2026-12-23T12:00:00Z'", [])
        .unwrap();
    db.execute(
        "UPDATE outputs SET kind='transcript' WHERE id=?1",
        [Uuid::from_u128(14).to_string()],
    )
    .unwrap();
    db.execute(
        "UPDATE outputs SET metadata_json='{' WHERE id=?1",
        [Uuid::from_u128(13).to_string()],
    )
    .unwrap();
    drop(db);
    let first = app.images.list(0).unwrap();
    assert_eq!(
        (first.total, first.page_count, first.items.len()),
        (13, 2, 12)
    );
    assert_eq!(first.items[0].id, Uuid::from_u128(13).to_string());
    assert!(first.items[0].parameters.is_none());
    assert!(first.items[1].parameters.is_some());
    let last = app.images.list(u32::MAX).unwrap();
    assert_eq!((last.page, last.items.len()), (1, 1));
    assert_eq!(last.items[0].id, Uuid::from_u128(1).to_string());
}

#[test]
fn image_child() {
    if !std::env::current_dir()
        .unwrap()
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with(".pending-"))
    {
        return;
    }
    let prompt = fs::read_to_string("prompt.txt").unwrap();
    println!("{prompt}");
    if prompt == "wait" {
        std::thread::sleep(Duration::from_secs(20));
    }
    fs::write("result.png", output::fixture()).unwrap();
}

#[tokio::test]
async fn owns_child_checks_output_and_stops_exact_jobs() {
    let dir = Directory::new();
    let app = AppState::new(&dir.0).unwrap();
    let jobs = app.images.clone();
    app.processes
        .run_test_with_cleanup(async move {
            let request = request();
            let args = arguments(&request, Path::new("checkpoint.safetensors"), 0).unwrap();
            assert!(!args.join(" ").contains("private-text"));
            assert!(args.windows(2).any(|pair| pair == ["--backend", "cpu"]));
            let cpu = jobs.engines.reserve_image_cpu().await.unwrap();
            assert!(jobs.engines.reserve_image_cpu().await.is_err());
            drop(cpu);
            for mode in ["success", "cancel", "timeout"] {
                let status = jobs.begin(&request).unwrap();
                assert!(jobs.begin(&request).is_err());
                let stage = output::Stage::new(&jobs.data, status.id).unwrap();
                let path = stage.directory.clone();
                stage
                    .prompts(
                        if mode == "success" {
                            &request.prompt
                        } else {
                            "wait"
                        },
                        "",
                    )
                    .unwrap();
                jobs.advance(Phase::Running).unwrap();
                let pid = jobs
                    .processes
                    .spawn_image(
                        &std::env::current_exe().unwrap(),
                        &[
                            "--exact".into(),
                            "images::tests::image_child".into(),
                            "--nocapture".into(),
                        ],
                        &path,
                    )
                    .await
                    .unwrap();
                assert!(!jobs.cancel(Uuid::new_v4()));
                if mode == "cancel" {
                    assert!(jobs.cancel(status.id));
                }
                let limit = if mode == "timeout" {
                    Duration::from_millis(100)
                } else {
                    Duration::from_secs(5)
                };
                let result = jobs.wait(&pid, limit).await;
                assert!(jobs.processes.logs(&pid).await.is_empty());
                if mode == "success" {
                    result.unwrap();
                    jobs.advance(Phase::Saving).unwrap();
                    assert!(!jobs.cancel(status.id));
                    let params =
                        repository::ImageParameters::new(&request, "test".into(), status.seed);
                    let published = stage.publish(&jobs.database, &params).unwrap();
                    assert!(Path::new(&published).is_file());
                    jobs.finish(Ok(published));
                    assert!(jobs
                        .preview(status.id, false)
                        .unwrap()
                        .starts_with(b"\x89PNG"));
                    assert!(jobs.preview(Uuid::new_v4(), false).is_err());
                } else {
                    jobs.finish(Err(result.unwrap_err()));
                    assert!(
                        jobs.status().unwrap().phase
                            == if mode == "cancel" {
                                Phase::Cancelled
                            } else {
                                Phase::Failed
                            }
                    );
                }
                drop(stage);
                assert!(!path.exists());
            }
            assert_eq!(
                jobs.database
                    .connection()
                    .query_row("SELECT COUNT(*) FROM outputs WHERE kind='image'", [], |r| r
                        .get::<_, i64>(0))
                    .unwrap(),
                1
            );
            let status = jobs.begin(&request).unwrap();
            let failure = jobs.run(status, request).await.unwrap_err();
            assert!(matches!(failure, AppError::EnginePackage(_)));
            jobs.finish(Err(failure));
            assert!(!jobs.status().unwrap().phase.active());
        })
        .await;
}
