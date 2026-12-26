use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::Path,
    process::{ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use chrono::Utc;
use parking_lot::Mutex as ParkingMutex;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, BufReader},
    process::{Child, Command},
    sync::{mpsc, oneshot, Mutex},
    time::{sleep, timeout, Instant},
};
use uuid::Uuid;

use crate::errors::{AppError, AppResult};

use super::{EngineLifecycle, ProcessSummary, SpawnedProcess};

const MAX_ARGUMENTS: usize = 256;
const MAX_ARGUMENT_BYTES: usize = 64 * 1024;
const MAX_LOG_LINES: usize = 2_000;
const MAX_LOG_LINE_BYTES: usize = 16 * 1024;
const DEFAULT_STOP_GRACE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Default)]
pub struct SpawnOptions {
    pub environment: BTreeMap<String, String>,
}

struct ProcessRecord {
    summary: ParkingMutex<ProcessSummary>,
    logs: Arc<ParkingMutex<VecDeque<String>>>,
    control: mpsc::Sender<ProcessControl>,
}

type PrivateReader = Box<dyn FnMut(&[u8]) + Send>;

struct PrivateOutput<'a> {
    image_directory: Option<&'a Path>,
    consume: PrivateReader,
}

enum ProcessControl {
    #[cfg(test)]
    SimulateCrash,
    Stop {
        grace: Duration,
        reply: oneshot::Sender<AppResult<()>>,
    },
}

#[derive(Clone, Default)]
pub struct ProcessManager {
    processes: Arc<Mutex<HashMap<String, Arc<ProcessRecord>>>>,
    shutting_down: Arc<AtomicBool>,
}

impl ProcessManager {
    pub async fn spawn_owned(
        &self,
        label: &str,
        executable: &Path,
        args: &[String],
        options: SpawnOptions,
    ) -> AppResult<String> {
        self.spawn(label, executable, args, options, None)
            .await
            .map(|process| process.id)
    }

    // The CLI can echo prompts. Keep both streams out of the normal log capture.
    pub async fn spawn_image(
        &self,
        executable: &Path,
        args: &[String],
        directory: &Path,
        consume: impl FnMut(&[u8]) + Send + 'static,
    ) -> AppResult<SpawnedProcess> {
        self.spawn(
            "Image generation",
            executable,
            args,
            SpawnOptions::default(),
            Some(PrivateOutput {
                image_directory: Some(directory),
                consume: Box::new(consume),
            }),
        )
        .await
    }

    async fn spawn(
        &self,
        label: &str,
        executable: &Path,
        args: &[String],
        options: SpawnOptions,
        private: Option<PrivateOutput<'_>>,
    ) -> AppResult<SpawnedProcess> {
        validate_spawn(label, args, &options.environment)?;
        let executable = canonical_executable(executable)?;
        let mut command = Command::new(&executable);
        command
            .args(args)
            .env_clear()
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .kill_on_drop(true);
        let image_directory = private.as_ref().and_then(|output| output.image_directory);
        if private.is_some() {
            if let Some(directory) = image_directory.or(executable.parent()) {
                command.current_dir(directory);
            }
            command.stderr(Stdio::null());
            #[cfg(windows)]
            command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        } else {
            command.stderr(Stdio::piped());
        }
        apply_baseline_environment(&mut command);
        command.envs(options.environment);

        // Serialize spawn and registration with the final shutdown snapshot.
        let mut processes = self.processes.lock().await;
        if self.shutting_down.load(Ordering::Acquire) {
            return Err(AppError::Process("the application is shutting down".into()));
        }
        let mut child = command
            .spawn()
            .map_err(|error| AppError::Process(format!("could not start {label}: {error}")))?;
        let id = Uuid::new_v4().to_string();
        let process = SpawnedProcess::new(id.clone(), &child, image_directory.is_some());
        let logs = Arc::new(ParkingMutex::new(VecDeque::with_capacity(MAX_LOG_LINES)));
        let mut readers = Vec::new();
        if let Some(mut stdout) = child.stdout.take() {
            if let Some(PrivateOutput { mut consume, .. }) = private {
                readers.push(tauri::async_runtime::spawn(async move {
                    let mut buffer = [0u8; 4096];
                    while let Ok(count @ 1..) = stdout.read(&mut buffer).await {
                        consume(&buffer[..count]);
                    }
                }));
            } else {
                readers.push(Self::capture(stdout, Arc::clone(&logs), "stdout"));
            }
        }
        if let Some(stderr) = child.stderr.take() {
            readers.push(Self::capture(stderr, Arc::clone(&logs), "stderr"));
        }
        let (control, receiver) = mpsc::channel(1);
        let record = Arc::new(ProcessRecord {
            summary: ParkingMutex::new(ProcessSummary {
                id: id.clone(),
                label: label.trim().into(),
                pid: child.id(),
                state: EngineLifecycle::Starting,
                started_at: Utc::now().to_rfc3339(),
                ended_at: None,
                exit_code: None,
            }),
            logs,
            control,
        });
        processes.insert(id, Arc::clone(&record));
        tauri::async_runtime::spawn(Self::supervise(child, record, receiver, readers));
        Ok(process)
    }

    async fn supervise(
        mut child: Child,
        record: Arc<ProcessRecord>,
        mut receiver: mpsc::Receiver<ProcessControl>,
        readers: Vec<tauri::async_runtime::JoinHandle<()>>,
    ) {
        tokio::select! {
            result = child.wait() => {
                // Include final stderr diagnostics before publishing the exit. An inherited
                // pipe in another process must not delay shutdown indefinitely.
                let _ = timeout(Duration::from_millis(150), async {
                    for reader in readers {
                        let _ = reader.await;
                    }
                }).await;
                finish_process(&record, result, false);
            }
            control = receiver.recv() => {
                #[cfg(test)]
                if matches!(control, Some(ProcessControl::SimulateCrash)) {
                    child.start_kill().unwrap();
                    finish_process(&record, child.wait().await, false);
                    return;
                }
                if let Some(ProcessControl::Stop { grace, reply }) = control {
                    record.summary.lock().state = EngineLifecycle::Stopping;
                    let result = match timeout(grace, child.wait()).await {
                        Ok(wait_result) => wait_result
                            .map(|status| {
                                finish_process(&record, Ok(status), true);
                            })
                            .map_err(|error| AppError::Process(format!("could not wait for the owned process: {error}"))),
                        Err(_) => child.kill().await
                            .map(|_| {
                                finish_stopped_process(&record, None);
                            })
                            .map_err(|error| AppError::Process(format!("could not force-stop the owned process: {error}"))),
                    };
                    if result.is_err() {
                        finish_error_process(&record);
                    }
                    let _ = reply.send(result);
                }
            }
        }
    }

    fn capture<R>(
        reader: R,
        buffer: Arc<ParkingMutex<VecDeque<String>>>,
        stream: &'static str,
    ) -> tauri::async_runtime::JoinHandle<()>
    where
        R: tokio::io::AsyncRead + Unpin + Send + 'static,
    {
        tauri::async_runtime::spawn(async move {
            let mut reader = BufReader::new(reader);
            let mut pending = Vec::with_capacity(1_024);
            let mut truncated = false;
            while let Ok(available) = reader.fill_buf().await {
                if available.is_empty() {
                    if !pending.is_empty() || truncated {
                        push_log_line(&buffer, stream, &pending, truncated);
                    }
                    break;
                }
                let consumed = available
                    .iter()
                    .position(|byte| *byte == b'\n')
                    .map(|index| index + 1)
                    .unwrap_or(available.len());
                let remaining = MAX_LOG_LINE_BYTES.saturating_sub(pending.len());
                let copied = consumed.min(remaining);
                pending.extend_from_slice(&available[..copied]);
                truncated |= copied < consumed;
                let ended_line = available[..consumed].ends_with(b"\n");
                reader.consume(consumed);
                if ended_line {
                    push_log_line(&buffer, stream, &pending, truncated);
                    pending.clear();
                    truncated = false;
                }
            }
        })
    }

    pub async fn stop(&self, id: &str) -> AppResult<()> {
        self.stop_with_grace(id, DEFAULT_STOP_GRACE).await
    }

    pub async fn stop_with_grace(&self, id: &str, grace: Duration) -> AppResult<()> {
        let record = self
            .processes
            .lock()
            .await
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::Process(format!("owned process {id} was not found")))?;
        {
            let mut summary = record.summary.lock();
            if summary.state.is_terminal() {
                return Ok(());
            }
            summary.state = EngineLifecycle::Stopping;
        }
        let (reply, response) = oneshot::channel();
        if record
            .control
            .send(ProcessControl::Stop { grace, reply })
            .await
            .is_err()
        {
            return Ok(());
        }
        response.await.unwrap_or(Ok(()))
    }

    #[cfg(test)]
    pub async fn run_test_with_cleanup(
        &self,
        test: impl std::future::Future<Output = ()> + Send + 'static,
    ) {
        // Tokio captures assertions in the test task so cleanup runs before unwinding.
        let result = tokio::spawn(test).await;
        let remaining = self.active_count().await;
        self.stop_all().await;
        if let Err(error) = result {
            std::panic::resume_unwind(error.into_panic());
        }
        assert_eq!(remaining, 0, "test left a child running");
    }

    #[cfg(test)]
    pub async fn inject_test_stderr(&self, id: &str, diagnostic: &[u8]) {
        let record = self.processes.lock().await[id].clone();
        push_log_line(&record.logs, "stderr", diagnostic, false);
    }

    #[cfg(test)]
    pub async fn simulate_crash(&self, id: &str) {
        let record = self.processes.lock().await[id].clone();
        record
            .control
            .send(ProcessControl::SimulateCrash)
            .await
            .unwrap();
        timeout(Duration::from_secs(5), async {
            while !record.summary.lock().state.is_terminal() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(record.summary.lock().state, EngineLifecycle::Crashed);
    }

    pub async fn stop_all(&self) {
        self.shutting_down.store(true, Ordering::Release);
        let ids: Vec<String> = self
            .processes
            .lock()
            .await
            .iter()
            .filter(|(_, process)| !process.summary.lock().state.is_terminal())
            .map(|(id, _)| id.clone())
            .collect();
        for id in ids {
            let _ = self.stop(&id).await;
        }
    }

    pub async fn set_state(&self, id: &str, state: EngineLifecycle) -> AppResult<()> {
        let record = self
            .processes
            .lock()
            .await
            .get(id)
            .cloned()
            .ok_or_else(|| AppError::Process(format!("owned process {id} was not found")))?;
        let mut summary = record.summary.lock();
        if summary.state.is_terminal() || summary.state == EngineLifecycle::Stopping {
            return Err(AppError::Process(format!(
                "owned process {id} is stopping or has already exited"
            )));
        }
        summary.state = state;
        Ok(())
    }

    pub async fn active_count(&self) -> usize {
        self.processes
            .lock()
            .await
            .values()
            .filter(|process| !process.summary.lock().state.is_terminal())
            .count()
    }

    pub async fn summary(&self, id: &str) -> Option<ProcessSummary> {
        self.processes
            .lock()
            .await
            .get(id)
            .map(|process| process.summary.lock().clone())
    }

    pub async fn summaries(&self) -> Vec<ProcessSummary> {
        let mut summaries: Vec<_> = self
            .processes
            .lock()
            .await
            .values()
            .map(|process| process.summary.lock().clone())
            .collect();
        summaries.sort_by(|left, right| right.started_at.cmp(&left.started_at));
        summaries
    }

    pub async fn logs(&self, id: &str) -> Vec<String> {
        self.processes
            .lock()
            .await
            .get(id)
            .map(|process| process.logs.lock().iter().cloned().collect())
            .unwrap_or_default()
    }

    pub async fn run_owned_probe(
        &self,
        label: &str,
        executable: &Path,
        args: &[String],
        options: SpawnOptions,
        probe_timeout: Duration,
    ) -> AppResult<Vec<String>> {
        let id = self.spawn_owned(label, executable, args, options).await?;
        let deadline = Instant::now() + probe_timeout;
        loop {
            let summary = self
                .summary(&id)
                .await
                .ok_or_else(|| AppError::Process(format!("owned probe {id} disappeared")))?;
            if summary.state.is_terminal() {
                // Log readers finish independently of the child waiter.
                sleep(Duration::from_millis(20)).await;
                let logs = self.logs(&id).await;
                if summary.state == EngineLifecycle::Stopped && summary.exit_code == Some(0) {
                    return Ok(logs);
                }
                let detail = logs
                    .last()
                    .cloned()
                    .unwrap_or_else(|| "the probe produced no diagnostic output".into());
                return Err(AppError::Process(format!(
                    "{label} failed with {:?}: {detail}",
                    summary.exit_code
                )));
            }
            if Instant::now() >= deadline {
                let _ = self.stop_with_grace(&id, Duration::from_millis(100)).await;
                return Err(AppError::Process(format!("{label} timed out")));
            }
            sleep(Duration::from_millis(20)).await;
        }
    }

    pub async fn run_probe(&self, executable: &str, args: &[&str]) -> AppResult<String> {
        let path = system_tool(executable)
            .ok_or_else(|| AppError::Probe("System tool unavailable".into()))?;
        let args = args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
        let mut options = SpawnOptions::default();
        // Some Windows NVML builds require ProgramFiles for initialization.
        // Keep this exception local to the NVIDIA utility.
        if executable == "nvidia-smi.exe" {
            if let Ok(root) = std::env::var("ProgramFiles") {
                options.environment.insert("ProgramFiles".into(), root);
            }
        }
        self.private_probe(&path, &args, options, Duration::from_secs(4))
            .await
    }

    // System telemetry goes only to its caller. Register each short-lived child
    // for shutdown, bound the output and release its record after it exits.
    async fn private_probe(
        &self,
        path: &Path,
        args: &[String],
        options: SpawnOptions,
        limit: Duration,
    ) -> AppResult<String> {
        const MAX_BYTES: usize = 64 * 1024;
        let buffer = Arc::new(ParkingMutex::new(Vec::new()));
        let sink = buffer.clone();
        let process = self
            .spawn(
                "Hardware probe",
                path,
                args,
                options,
                Some(PrivateOutput {
                    image_directory: None,
                    consume: Box::new(move |bytes| {
                        let mut output = sink.lock();
                        let remaining = MAX_BYTES + 1 - output.len();
                        output.extend_from_slice(&bytes[..remaining.min(bytes.len())]);
                    }),
                }),
            )
            .await?;
        let id = process.id;
        let manager = self.clone();
        let (mut send, receive) = oneshot::channel();
        // A dropped caller (including a finished generation) cancels this
        // specific probe. Its supervisor still owns the OS handle.
        tauri::async_runtime::spawn(async move {
            let wait = async {
                while let Some(summary) = manager.summary(&id).await {
                    if summary.state.is_terminal() {
                        return summary.state == EngineLifecycle::Stopped
                            && summary.exit_code == Some(0);
                    }
                    sleep(Duration::from_millis(15)).await;
                }
                false
            };
            let success = tokio::select! {
                _ = send.closed() => false,
                result = timeout(limit, wait) => result.unwrap_or(false),
            };
            if !success {
                let _ = manager.stop_with_grace(&id, Duration::ZERO).await;
            }
            let mut records = manager.processes.lock().await;
            if records
                .get(&id)
                .is_some_and(|record| record.summary.lock().state.is_terminal())
            {
                records.remove(&id);
            }
            let _ = send.send(success);
        });
        if !receive.await.unwrap_or(false) {
            return Err(AppError::Probe("Hardware probe failed or timed out".into()));
        }
        let output = Arc::try_unwrap(buffer)
            .map_err(|_| AppError::Probe("Incomplete hardware report".into()))?
            .into_inner();
        if output.len() > MAX_BYTES {
            return Err(AppError::Probe(
                "Hardware report exceeded the size limit".into(),
            ));
        }
        Ok(String::from_utf8_lossy(&output).trim().to_owned())
    }
}

#[cfg(windows)]
fn system_tool(executable: &str) -> Option<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

    if !matches!(executable, "nvidia-smi.exe" | "pnputil.exe") {
        return None;
    }
    let mut directory = [0u16; 512];
    // SAFETY: Windows receives the writable buffer's capacity in UTF-16 units.
    let count =
        unsafe { GetSystemDirectoryW(directory.as_mut_ptr(), directory.len() as u32) } as usize;
    if count == 0 || count >= directory.len() {
        return None;
    }
    let root = std::path::PathBuf::from(std::ffi::OsString::from_wide(&directory[..count]));
    Some(root.join(executable))
}

#[cfg(not(windows))]
fn system_tool(_: &str) -> Option<std::path::PathBuf> {
    None
}

fn validate_spawn(
    label: &str,
    args: &[String],
    environment: &BTreeMap<String, String>,
) -> AppResult<()> {
    if label.trim().is_empty() || label.len() > 128 || label.contains(['\r', '\n', '\0']) {
        return Err(AppError::Process("the process label is invalid".into()));
    }
    if args.len() > MAX_ARGUMENTS
        || args.iter().map(String::len).sum::<usize>() > MAX_ARGUMENT_BYTES
        || args.iter().any(|argument| argument.contains('\0'))
    {
        return Err(AppError::Process(
            "the process argument list exceeds its safety limits".into(),
        ));
    }
    if environment
        .iter()
        .any(|(key, value)| key.is_empty() || key.contains(['=', '\0']) || value.contains('\0'))
    {
        return Err(AppError::Process(
            "the process environment contains an invalid entry".into(),
        ));
    }
    Ok(())
}

fn canonical_executable(executable: &Path) -> AppResult<std::path::PathBuf> {
    if !executable.is_absolute() {
        return Err(AppError::Process(
            "the executable path must be absolute".into(),
        ));
    }
    let canonical = std::fs::canonicalize(executable)
        .map_err(|error| AppError::Process(format!("the executable is unavailable: {error}")))?;
    if !std::fs::metadata(&canonical)?.is_file() {
        return Err(AppError::Process(
            "the executable path is not a regular file".into(),
        ));
    }
    Ok(canonical)
}

fn apply_baseline_environment(command: &mut Command) {
    #[cfg(windows)]
    const KEYS: &[&str] = &["SystemRoot", "WINDIR", "TEMP", "TMP"];
    #[cfg(not(windows))]
    const KEYS: &[&str] = &["HOME", "LANG", "PATH", "TMPDIR"];
    for key in KEYS {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
}

fn exit_state(state: EngineLifecycle, success: bool, stop_requested: bool) -> EngineLifecycle {
    let serving = matches!(state, EngineLifecycle::Ready | EngineLifecycle::Busy);
    if stop_requested || state == EngineLifecycle::Stopping || (success && !serving) {
        EngineLifecycle::Stopped
    } else {
        EngineLifecycle::Crashed
    }
}

fn finish_process(
    record: &ProcessRecord,
    result: std::io::Result<ExitStatus>,
    stop_requested: bool,
) {
    match result {
        Ok(status) => {
            let mut summary = record.summary.lock();
            summary.state = exit_state(summary.state, status.success(), stop_requested);
            summary.exit_code = status.code();
            summary.ended_at = Some(Utc::now().to_rfc3339());
        }
        Err(_) => finish_error_process(record),
    }
}

fn finish_stopped_process(record: &ProcessRecord, exit_code: Option<i32>) {
    let mut summary = record.summary.lock();
    summary.state = EngineLifecycle::Stopped;
    summary.exit_code = exit_code;
    summary.ended_at = Some(Utc::now().to_rfc3339());
}

fn finish_error_process(record: &ProcessRecord) {
    let mut summary = record.summary.lock();
    summary.state = EngineLifecycle::Error;
    summary.ended_at = Some(Utc::now().to_rfc3339());
}

fn push_log_line(
    buffer: &ParkingMutex<VecDeque<String>>,
    stream: &str,
    bytes: &[u8],
    truncated: bool,
) {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_end_matches(['\r', '\n']);
    let text = redact_log_line(text);
    let suffix = if truncated { " [truncated]" } else { "" };
    let mut target = buffer.lock();
    if target.len() == MAX_LOG_LINES {
        target.pop_front();
    }
    target.push_back(format!("[{stream}] {text}{suffix}"));
}

fn redact_log_line(line: &str) -> String {
    const MARKERS: &[&str] = &["api_key=", "apikey=", "token=", "authorization:"];
    let lower = line.to_ascii_lowercase();
    let mut first = None;
    for marker in MARKERS {
        if let Some(index) = lower.find(marker) {
            if first.map(|current| index < current).unwrap_or(true) {
                first = Some(index + marker.len());
            }
        }
    }
    match first {
        Some(value_start) => format!("{}[REDACTED]", &line[..value_start]),
        None => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::time::{sleep, Instant};

    struct TestExecutable(std::path::PathBuf);

    impl TestExecutable {
        fn copy_from_current() -> Self {
            let source = std::env::current_exe().unwrap();
            let extension = source
                .extension()
                .and_then(|value| value.to_str())
                .unwrap_or_default();
            let filename = if extension.is_empty() {
                format!("neuraloc-process-fixture-{}", Uuid::new_v4())
            } else {
                format!("neuraloc-process-fixture-{}.{}", Uuid::new_v4(), extension)
            };
            let destination = std::env::temp_dir().join(filename);
            std::fs::copy(source, &destination).unwrap();
            Self(destination)
        }
    }

    impl Drop for TestExecutable {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    #[test]
    fn process_fixture_entrypoint() {
        if std::env::var("NEURALOC_PROCESS_FIXTURE").as_deref() != Ok("1") {
            return;
        }
        println!("fixture ready");
        eprintln!("token=fixture-secret");
        match std::env::var("NEURALOC_PROCESS_FIXTURE_MODE").as_deref() {
            Ok("crash") => {
                eprint!("fatal: out of memory");
                std::process::exit(17)
            }
            Ok("wait") => std::thread::sleep(Duration::from_secs(30)),
            Ok("large") => println!("{}", "x".repeat(65_537)),
            _ => {}
        }
    }

    fn fixture_options(mode: &str) -> SpawnOptions {
        SpawnOptions {
            environment: BTreeMap::from([
                ("NEURALOC_PROCESS_FIXTURE".into(), "1".into()),
                ("NEURALOC_PROCESS_FIXTURE_MODE".into(), mode.into()),
            ]),
        }
    }

    fn fixture_args() -> Vec<String> {
        vec![
            "--exact".into(),
            "processes::manager::tests::process_fixture_entrypoint".into(),
            "--nocapture".into(),
            "--test-threads=1".into(),
        ]
    }

    #[tokio::test]
    async fn hardware_probes_are_private_bounded_and_released() {
        assert!(system_tool("..\\nvidia-smi.exe").is_none());
        assert!(system_tool("cmd.exe").is_none());
        let manager = ProcessManager::default();
        let executable = TestExecutable::copy_from_current();
        let args = fixture_args();
        let probe =
            |mode, limit| manager.private_probe(&executable.0, &args, fixture_options(mode), limit);
        let output = probe("exit", Duration::from_secs(4)).await.unwrap();
        assert!(output.contains("fixture ready"));
        assert!(!output.contains("secret"));
        assert!(probe("large", Duration::from_secs(4)).await.is_err());
        assert!(probe("crash", Duration::from_secs(4)).await.is_err());
        assert!(probe("wait", Duration::from_millis(100)).await.is_err());
        assert!(manager.summaries().await.is_empty());
        // Dropping an in-flight reading must also reap its process.
        {
            let reading = probe("wait", Duration::from_secs(30));
            tokio::pin!(reading);
            tokio::select! {
                _ = &mut reading => panic!("probe exited early"),
                _ = sleep(Duration::from_millis(100)) => {}
            }
            let active = manager.summaries().await;
            assert_eq!(active.len(), 1);
            assert!(manager.logs(&active[0].id).await.is_empty());
        }
        timeout(Duration::from_secs(3), async {
            while !manager.summaries().await.is_empty() {
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .unwrap();
        manager.stop_all().await;
        assert!(probe("exit", Duration::from_secs(4)).await.is_err());
    }

    async fn wait_for_terminal(manager: &ProcessManager, id: &str) -> ProcessSummary {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let summary = manager.summary(id).await.unwrap();
            if summary.state.is_terminal() {
                return summary;
            }
            assert!(
                Instant::now() < deadline,
                "process did not reach a terminal state"
            );
            sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn tracks_natural_exit_and_redacts_logs() {
        let manager = ProcessManager::default();
        let executable = TestExecutable::copy_from_current();
        let id = manager
            .spawn_owned(
                "fixture",
                &executable.0,
                &fixture_args(),
                fixture_options("exit"),
            )
            .await
            .unwrap();
        let summary = wait_for_terminal(&manager, &id).await;
        assert_eq!(summary.state, EngineLifecycle::Stopped);
        assert_eq!(summary.exit_code, Some(0));
        assert!(summary.ended_at.is_some());

        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            let logs = manager.logs(&id).await;
            if logs.iter().any(|line| line.contains("[REDACTED]")) {
                assert!(!logs.iter().any(|line| line.contains("fixture-secret")));
                break;
            }
            assert!(Instant::now() < deadline, "fixture logs were not captured");
            sleep(Duration::from_millis(20)).await;
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn marks_nonzero_natural_exit_as_crashed() {
        let manager = ProcessManager::default();
        let executable = TestExecutable::copy_from_current();
        let id = manager
            .spawn_owned(
                "fixture",
                &executable.0,
                &fixture_args(),
                fixture_options("crash"),
            )
            .await
            .unwrap();
        let summary = wait_for_terminal(&manager, &id).await;
        assert_eq!(summary.state, EngineLifecycle::Crashed);
        assert_eq!(summary.exit_code, Some(17));
        assert!(manager
            .logs(&id)
            .await
            .iter()
            .any(|line| line == "[stderr] fatal: out of memory"));
    }

    #[test]
    fn only_unexpected_serving_exits_treat_success_as_a_crash() {
        use EngineLifecycle::*;
        for state in [Ready, Busy] {
            assert_eq!(exit_state(state, true, false), Crashed);
            assert_eq!(exit_state(state, false, true), Stopped);
        }
        assert_eq!(exit_state(Stopping, false, false), Stopped);
        assert_eq!(exit_state(Starting, true, false), Stopped);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn shutdown_rejects_late_spawns_from_other_handles() {
        let manager = ProcessManager::default();
        let other = manager.clone();
        let executable = TestExecutable::copy_from_current();
        manager.stop_all().await;
        assert!(other
            .spawn_owned(
                "fixture",
                &executable.0,
                &fixture_args(),
                fixture_options("exit")
            )
            .await
            .is_err());
        assert_eq!(manager.active_count().await, 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn force_stops_an_owned_process_after_the_grace_period() {
        let manager = ProcessManager::default();
        let executable = TestExecutable::copy_from_current();
        let id = manager
            .spawn_owned(
                "fixture",
                &executable.0,
                &fixture_args(),
                fixture_options("wait"),
            )
            .await
            .unwrap();
        manager
            .stop_with_grace(&id, Duration::from_millis(25))
            .await
            .unwrap();
        let summary = manager.summary(&id).await.unwrap();
        assert_eq!(summary.state, EngineLifecycle::Stopped);
        assert!(summary.ended_at.is_some());
        assert_eq!(manager.active_count().await, 0);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn runs_a_bounded_owned_probe() {
        let manager = ProcessManager::default();
        let executable = TestExecutable::copy_from_current();
        let logs = manager
            .run_owned_probe(
                "fixture version probe",
                &executable.0,
                &fixture_args(),
                fixture_options("exit"),
                Duration::from_secs(2),
            )
            .await
            .unwrap();
        assert!(logs.iter().any(|line| line.contains("fixture ready")));
        assert!(logs.iter().any(|line| line.contains("[REDACTED]")));
    }

    #[test]
    fn bounds_and_redacts_captured_lines() {
        let buffer = ParkingMutex::new(VecDeque::new());
        let input = format!("api_key={}\n", "x".repeat(MAX_LOG_LINE_BYTES + 100));
        push_log_line(&buffer, "stderr", input.as_bytes(), true);
        let line = buffer.lock().front().unwrap().clone();
        assert!(line.contains("api_key=[REDACTED]"));
        assert!(!line.contains(&"x".repeat(32)));
        assert!(line.ends_with("[truncated]"));
    }
}
