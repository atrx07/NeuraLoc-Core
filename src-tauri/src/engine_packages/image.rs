use std::{path::Path, time::Duration};

use sha2::{Digest, Sha256};

use crate::{
    errors::{AppError, AppResult},
    processes::{ProcessManager, SpawnOptions},
};

use super::{EnginePackageManifest, InstalledPackageFile, SD_CPU_PACKAGE_ID, SD_VULKAN_PACKAGE_ID};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageBackend {
    Cpu,
    Vulkan,
}

impl ImageBackend {
    pub fn package_id(self) -> &'static str {
        match self {
            Self::Cpu => SD_CPU_PACKAGE_ID,
            Self::Vulkan => SD_VULKAN_PACKAGE_ID,
        }
    }

    pub(super) fn for_package(id: &str) -> Option<Self> {
        match id {
            SD_CPU_PACKAGE_ID => Some(Self::Cpu),
            SD_VULKAN_PACKAGE_ID => Some(Self::Vulkan),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VulkanDevice {
    pub index: u8,
    pub name: String,
}

impl VulkanDevice {
    pub fn valid_name(name: &str) -> bool {
        !name.is_empty()
            && name == name.trim()
            && name.len() <= 256
            && !name.chars().any(char::is_control)
    }
}

// SHA-256 of sorted "relative-path sha256\n" entries from the pinned Windows ZIP.
const CPU_INVENTORY: &str = "311c2589c38df52d81a061524b77049bd809f0c2dfa4ce1e07a32d5ff1f6d0e0";
const VULKAN_INVENTORY: &str = "d8a7fb0069b6255ec3bb31a83a3d80b21476c9cd2f2d606f649e6775796bf62d";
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
    backend: ImageBackend,
    manifest: &EnginePackageManifest,
    directory: &Path,
    files: &[InstalledPackageFile],
) -> AppResult<Vec<VulkanDevice>> {
    let mut digest = Sha256::new();
    for file in files {
        if file.sha256.len() != 64 || !file.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(AppError::EnginePackage("Invalid image file digest".into()));
        }
        digest.update(format!("{} {}\n", file.path, file.sha256));
    }
    let (inventory, label) = match backend {
        ImageBackend::Cpu => (CPU_INVENTORY, "stable-diffusion.cpp CPU probe"),
        ImageBackend::Vulkan => (VULKAN_INVENTORY, "stable-diffusion.cpp Vulkan probe"),
    };
    if super::service::finalize_sha256(digest) != inventory {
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
                    label,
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
    validate_help(&help, &manifest.version, backend)?;
    validate_devices(&run("--list-devices").await?, backend)
}

fn payload(line: &str) -> &str {
    line.strip_prefix("[stdout] ")
        .or_else(|| line.strip_prefix("[stderr] "))
        .unwrap_or("")
        .trim()
}

fn validate_help(lines: &[String], commit: &str, backend: ImageBackend) -> AppResult<()> {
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
    let extra: &[&str] = match backend {
        ImageBackend::Cpu => &[],
        ImageBackend::Vulkan => &["--max-vram", "--auto-fit"],
    };
    for flag in REQUIRED.iter().chain(extra) {
        if !flags.contains(flag) {
            return Err(AppError::EnginePackage(format!(
                "Image runtime lacks {flag}"
            )));
        }
    }
    Ok(())
}

fn validate_devices(lines: &[String], backend: ImageBackend) -> AppResult<Vec<VulkanDevice>> {
    let mut devices = Vec::new();
    let mut cpu = false;
    for line in lines {
        // Only stdout's tab-separated device table is authoritative. Driver
        // diagnostics on stderr can mention devices that failed initialization.
        let Some((key, name)) = line
            .strip_prefix("[stdout] ")
            .and_then(|s| s.split_once('\t'))
        else {
            continue;
        };
        let name = name.trim();
        if !VulkanDevice::valid_name(name) {
            continue;
        }
        if key == "CPU" {
            cpu = true;
        }
        if backend == ImageBackend::Vulkan {
            let Some(index) = key
                .strip_prefix("Vulkan")
                .and_then(|n| n.parse::<u8>().ok())
            else {
                continue;
            };
            if key != format!("Vulkan{index}")
                || devices.iter().any(|d: &VulkanDevice| d.index == index)
            {
                return Err(AppError::EnginePackage(
                    "Ambiguous Vulkan device list".into(),
                ));
            }
            devices.push(VulkanDevice {
                index,
                name: name.into(),
            });
        }
    }
    if backend == ImageBackend::Cpu && !cpu {
        return Err(AppError::EnginePackage(
            "Image runtime did not report a CPU device".into(),
        ));
    }
    if backend == ImageBackend::Vulkan && devices.is_empty() {
        return Err(AppError::EnginePackage("No Vulkan image device was reported. Check the graphics driver or use the CPU runtime.".into()));
    }
    Ok(devices)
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
        validate_help(&lines, "9c4cbc6", ImageBackend::Cpu).unwrap();
        assert!(validate_help(&lines, "9c4cbc", ImageBackend::Cpu).is_err());
        assert!(validate_help(&lines, "9c4cbc6", ImageBackend::Vulkan).is_err());
        lines.push("[stdout] --max-vram <value>".into());
        lines.push("[stdout] --auto-fit on|off".into());
        validate_help(&lines, "9c4cbc6", ImageBackend::Vulkan).unwrap();
        for flag in ["--prompt-file", "--negative-prompt-file"] {
            let mut inline_only = lines.clone();
            inline_only.retain(|line| !line.contains(flag));
            assert!(validate_help(&inline_only, "9c4cbc6", ImageBackend::Cpu).is_err());
        }
        lines[1] = "[stdout]   --model-dir <string> path to --model".into();
        assert!(validate_help(&lines, "9c4cbc6", ImageBackend::Cpu).is_err());
    }

    #[test]
    fn requires_an_enumerated_cpu_not_a_loader_message() {
        validate_devices(&["[stdout] CPU\tExample CPU".into()], ImageBackend::Cpu).unwrap();
        assert!(validate_devices(
            &[
                "[stderr] load_backend: loaded CPU backend".into(),
                "[stdout] CPU\t".into()
            ],
            ImageBackend::Cpu
        )
        .is_err());
    }

    #[test]
    fn vulkan_requires_a_unique_enumerated_device() {
        let mut lines = vec![
            "[stdout] CPU\tHost".into(),
            "[stderr] Vulkan0\tFailed".into(),
            "[stdout] Vulkan1\t".into(),
            "[stdout] Vulkan-1\tBad".into(),
        ];
        assert!(validate_devices(&lines, ImageBackend::Vulkan).is_err());
        lines.push("[stdout] Vulkan0\tExample GPU".into());
        lines.push("[stdout] Vulkan2\tSecond".into());
        let devices = validate_devices(&lines, ImageBackend::Vulkan).unwrap();
        assert_eq!(devices.len(), 2);
        assert_eq!(
            (devices[0].index, devices[0].name.as_str()),
            (0, "Example GPU")
        );
        assert_eq!(devices[1].index, 2);
        lines.push("[stdout] Vulkan0\tAnother".into());
        assert!(validate_devices(&lines, ImageBackend::Vulkan).is_err());
    }
}
