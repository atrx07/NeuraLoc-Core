use super::*;
use crate::app_state::AppState;
use std::fs;

struct Directory(PathBuf);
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
    let dir = Directory(std::env::temp_dir().join(format!("neuraloc-image-{}", Uuid::new_v4())));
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
                    let published = stage.publish(&jobs.database, 256, 256, "{}").unwrap();
                    assert!(Path::new(&published.0).is_file());
                    jobs.finish(Ok(published));
                    assert!(jobs.preview(status.id).unwrap().starts_with(b"\x89PNG"));
                    assert!(jobs.preview(Uuid::new_v4()).is_err());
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
