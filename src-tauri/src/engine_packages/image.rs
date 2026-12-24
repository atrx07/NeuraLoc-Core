use std::{path::Path, time::Duration};

use sha2::{Digest, Sha256};

use crate::{
    errors::{AppError, AppResult},
    processes::{ProcessManager, SpawnOptions},
};

use super::{EnginePackageManifest, InstalledPackageFile};

// SHA-256 of sorted "relative-path sha256\n" entries from the pinned Windows ZIP.
const INVENTORY: &str = "311c2589c38df52d81a061524b77049bd809f0c2dfa4ce1e07a32d5ff1f6d0e0";
const REQUIRED: &[&str] = &[
    "--model",
    "--prompt",
    "--negative-prompt",
    "--prompt-file",
    "--negative-prompt-file",
    "--output",
    "--width",
    "--height",
    "--steps",
    "--seed",
    "--cfg-scale",
    "--sampling-method",
    "--threads",
    "--backend",
    "--list-devices",
];

pub(super) async fn probe(
    manager: &ProcessManager,
    manifest: &EnginePackageManifest,
    directory: &Path,
    files: &[InstalledPackageFile],
) -> AppResult<()> {
    let mut digest = Sha256::new();
    for file in files {
        if file.sha256.len() != 64 || !file.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::EnginePackage("Invalid image file digest".into()));
        }
        digest.update(format!("{} {}\n", file.path, file.sha256));
    }
    if super::service::finalize_sha256(digest) != INVENTORY {
        return Err(AppError::EnginePackage(
            "Image runtime files do not match the pinned inventory".into(),
        ));
    }
    let executable = directory.join("sd-cli.exe");
    let run = |flag: &'static str| {
        let path = &executable;
        async move {
            manager
                .run_owned_probe(
                    "stable-diffusion.cpp CPU probe",
                    path,
                    &[flag.into()],
                    SpawnOptions::default(),
                    Duration::from_secs(15),
                )
                .await
        }
    };
    // This build prints its commit in the help banner, not a numeric version.
    let help = run("--help").await?;
    validate_help(&help, &manifest.version)?;
    validate_devices(&run("--list-devices").await?)
}

fn payload(line: &str) -> &str {
    line.strip_prefix("[stdout] ")
        .or_else(|| line.strip_prefix("[stderr] "))
        .unwrap_or("")
        .trim()
}

fn validate_help(lines: &[String], commit: &str) -> AppResult<()> {
    let banner = format!("stable-diffusion.cpp version unknown, commit {commit}");
    if !lines.iter().any(|line| payload(line) == banner) {
        return Err(AppError::EnginePackage(
            "Unexpected stable-diffusion.cpp build".into(),
        ));
    }
    let flags: std::collections::HashSet<_> = lines
        .iter()
        .filter_map(|line| {
            let mut words = payload(line).split_ascii_whitespace();
            let first = words.next()?;
            if first.starts_with("--") {
                Some(first)
            } else if first.starts_with('-') && first.ends_with(',') {
                words.next()
            } else {
                None
            }
        })
        .collect();
    for flag in REQUIRED {
        if !flags.contains(flag) {
            return Err(AppError::EnginePackage(format!(
                "Image runtime lacks {flag}"
            )));
        }
    }
    Ok(())
}

fn validate_devices(lines: &[String]) -> AppResult<()> {
    if !lines.iter().any(|line| {
        payload(line)
            .strip_prefix("CPU\t")
            .is_some_and(|name| !name.trim().is_empty())
    }) {
        return Err(AppError::EnginePackage(
            "Image runtime did not report a CPU device".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_exact_build_and_declared_flags_not_mentions() {
        let mut lines =
            vec!["[stderr] stable-diffusion.cpp version unknown, commit 9c4cbc6".to_string()];
        lines.extend(
            REQUIRED
                .iter()
                .map(|flag| format!("[stdout]   {flag} <string>")),
        );
        lines[1] = "[stdout]   -m, --model <string>".into();
        validate_help(&lines, "9c4cbc6").unwrap();
        assert!(validate_help(&lines, "9c4cbc").is_err());
        for flag in ["--prompt-file", "--negative-prompt-file"] {
            let mut inline_only = lines.clone();
            inline_only.retain(|line| !line.contains(flag));
            assert!(validate_help(&inline_only, "9c4cbc6").is_err());
        }
        lines[1] = "[stdout]   --model-dir <string> path to --model".into();
        assert!(validate_help(&lines, "9c4cbc6").is_err());
    }

    #[test]
    fn requires_an_enumerated_cpu_not_a_loader_message() {
        validate_devices(&["[stdout] CPU\tExample CPU".into()]).unwrap();
        assert!(validate_devices(&[
            "[stderr] load_backend: loaded CPU backend".into(),
            "[stdout] CPU\t".into()
        ])
        .is_err());
    }
}
