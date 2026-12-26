//! Device-wide telemetry only. Never infer a Vulkan device from an NVIDIA index.
use serde::{Deserialize, Serialize};
use std::time::Duration;

use crate::{engine_packages::VulkanDevice, processes::ProcessManager};

const MIB: u64 = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct VramReading {
    total_bytes: u64,
    free_bytes: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedDevice {
    #[serde(flatten)]
    device: VulkanDevice,
    #[serde(skip_serializing_if = "Option::is_none")]
    vram: Option<VramReading>,
}

// PCI location is used only in memory to correlate subsequent samples.
#[derive(Clone)]
pub(super) struct Adapter {
    name: String,
    location: String,
    reading: VramReading,
}

fn valid_location(location: &str) -> bool {
    let Some((domain, rest)) = location.split_once(':') else {
        return false;
    };
    let Some((bus, rest)) = rest.split_once(':') else {
        return false;
    };
    let Some((slot, function)) = rest.split_once('.') else {
        return false;
    };
    matches!(domain.len(), 4 | 8)
        && bus.len() == 2
        && slot.len() == 2
        && function.len() == 1
        && [domain, bus, slot, function]
            .iter()
            .all(|part| part.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn parse_row(line: &str) -> Option<Adapter> {
    let mut fields = line.split(',').map(str::trim);
    let name = fields.next()?;
    let location = fields.next()?;
    let mut bytes = || fields.next()?.parse::<u64>().ok()?.checked_mul(MIB);
    let total_bytes = bytes()?;
    let free_bytes = bytes()?;
    if fields.next().is_some()
        || !VulkanDevice::valid_name(name)
        || !valid_location(location)
        || !(1..(1_u64 << 53)).contains(&total_bytes)
        || free_bytes > total_bytes
    {
        return None;
    }
    Some(Adapter {
        name: name.into(),
        location: location.into(),
        reading: VramReading {
            total_bytes,
            free_bytes,
        },
    })
}

async fn read_adapters(processes: &ProcessManager) -> Vec<Adapter> {
    let probe = processes.run_probe(
        "nvidia-smi.exe",
        &[
            "--query-gpu=name,pci.bus_id,memory.total,memory.free",
            "--format=csv,noheader,nounits",
        ],
    );
    let Ok(Ok(report)) = tokio::time::timeout(Duration::from_secs(1), probe).await else {
        return Vec::new();
    };
    // A malformed row could conceal a duplicate name. Suppress the reading
    // instead of assigning another adapter's memory to this device.
    report
        .lines()
        .map(parse_row)
        .collect::<Option<Vec<_>>>()
        .unwrap_or_default()
}

fn match_adapter<'a>(
    devices: &[VulkanDevice],
    device: &VulkanDevice,
    adapters: &'a [Adapter],
) -> Option<&'a Adapter> {
    if devices.iter().filter(|d| d.name == device.name).count() != 1 || !devices.contains(device) {
        return None;
    }
    let mut matches = adapters.iter().filter(|gpu| gpu.name == device.name);
    let adapter = matches.next()?;
    matches.next().is_none().then_some(adapter)
}

pub async fn detect(processes: &ProcessManager, devices: Vec<VulkanDevice>) -> Vec<DetectedDevice> {
    let adapters = if devices.iter().any(|d| d.name.starts_with("NVIDIA ")) {
        read_adapters(processes).await
    } else {
        Vec::new()
    };
    devices
        .iter()
        .map(|device| DetectedDevice {
            device: device.clone(),
            vram: match_adapter(&devices, device, &adapters).map(|gpu| gpu.reading),
        })
        .collect()
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct VramReport {
    total_bytes: u64,
    free_at_launch_bytes: u64,
    lowest_free_bytes: Option<u64>,
    samples: u32,
}

impl VramReport {
    pub(super) fn record(&mut self, free: u64) {
        if free <= self.total_bytes {
            self.lowest_free_bytes = Some(
                self.lowest_free_bytes
                    .map_or(free, |lowest| lowest.min(free)),
            );
            self.samples = self.samples.saturating_add(1);
        }
    }

    pub(super) fn valid(&self) -> bool {
        (1..(1_u64 << 53)).contains(&self.total_bytes)
            && self.free_at_launch_bytes <= self.total_bytes
            && self
                .lowest_free_bytes
                .is_none_or(|free| free <= self.total_bytes)
            && (self.samples == 0) == self.lowest_free_bytes.is_none()
    }
}

impl Adapter {
    pub(super) async fn at_launch(
        processes: &ProcessManager,
        devices: &[VulkanDevice],
        selected: Option<&VulkanDevice>,
    ) -> Option<Self> {
        let device = selected.filter(|d| d.name.starts_with("NVIDIA "))?;
        let adapters = read_adapters(processes).await;
        match_adapter(devices, device, &adapters).cloned()
    }

    pub(super) fn report(&self) -> VramReport {
        VramReport {
            total_bytes: self.reading.total_bytes,
            free_at_launch_bytes: self.reading.free_bytes,
            lowest_free_bytes: None,
            samples: 0,
        }
    }

    fn free_bytes(&self, adapters: &[Self]) -> Option<u64> {
        let mut matches = adapters.iter().filter(|gpu| gpu.location == self.location);
        let current = matches.next()?;
        (matches.next().is_none()
            && current.name == self.name
            && current.reading.total_bytes == self.reading.total_bytes)
            .then_some(current.reading.free_bytes)
    }

    // The job polls cancellation independently. A busy driver never delays it.
    pub(super) async fn sample(processes: &ProcessManager, selected: Option<&Self>) -> Option<u64> {
        let Some(selected) = selected else {
            return std::future::pending().await;
        };
        tokio::time::sleep(Duration::from_secs(1)).await;
        selected.free_bytes(&read_adapters(processes).await)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(index: u8, name: &str) -> VulkanDevice {
        VulkanDevice {
            index,
            name: name.into(),
        }
    }

    #[test]
    fn accepts_zero_free_but_rejects_invalid_counters_and_addresses() {
        let valid = parse_row("NVIDIA GPU, 00000000:02:00.0, 8151, 0").unwrap();
        assert_eq!(
            valid.reading,
            VramReading {
                total_bytes: 8151 * MIB,
                free_bytes: 0
            }
        );
        for bad in [
            "",
            "0, 0",
            "100, 101",
            "8192, N/A",
            "3, -1",
            "4, 2, 1",
            "18446744073709551615, 1",
        ] {
            assert!(parse_row(&format!("NVIDIA GPU, 0000:02:00.0, {bad}")).is_none());
        }
        assert!(parse_row("NVIDIA GPU, N/A, 8192, 120").is_none());
    }

    #[test]
    fn gpu_indices_are_independent_and_ambiguous_names_have_no_reading() {
        let gpu0 = gpu(0, "Integrated");
        let gpu1 = gpu(1, "NVIDIA GPU");
        let adapters = [parse_row("NVIDIA GPU, 0000:02:00.0, 8192, 4096").unwrap()];
        let devices = [gpu0.clone(), gpu1.clone()];
        assert!(match_adapter(&devices, &gpu0, &adapters).is_none());
        assert_eq!(
            match_adapter(&devices, &gpu1, &adapters)
                .unwrap()
                .reading
                .free_bytes,
            4096 * MIB
        );
        assert!(match_adapter(&[gpu(0, "NVIDIA GPU"), gpu1.clone()], &gpu1, &adapters).is_none());
        assert!(
            match_adapter(&devices, &gpu1, &[adapters[0].clone(), adapters[0].clone()]).is_none()
        );
        assert!(match_adapter(&devices, &gpu(0, "NVIDIA GPU"), &adapters).is_none());
    }

    #[test]
    fn sampling_checks_identity_preserves_the_minimum_and_excludes_hardware_ids() {
        let adapter = parse_row("NVIDIA GPU, 0000:02:00.0, 8192, 8192").unwrap();
        let mut report = adapter.report();
        assert!(report.valid() && report.lowest_free_bytes.is_none());
        for row in [
            "NVIDIA GPU, 0000:02:00.0, 8192, 6000",
            "NVIDIA GPU, 0000:03:00.0, 8192, 25",
            "NVIDIA GPU, 0000:02:00.0, 6144, 15",
            "Different, 0000:02:00.0, 8192, 36",
            "NVIDIA GPU, 0000:02:00.0, 8192, 200",
            "NVIDIA GPU, 0000:02:00.0, 8192, 4000",
        ] {
            if let Some(free) = adapter.free_bytes(&[parse_row(row).unwrap()]) {
                report.record(free);
            }
        }
        assert_eq!(report.lowest_free_bytes, Some(200 * MIB));
        assert_eq!(report.samples, 3);
        assert!(report.valid());
        assert!(!serde_json::to_string(&report).unwrap().contains("0000:02"));
        report.record(0);
        assert_eq!(report.lowest_free_bytes, Some(0));
        report.lowest_free_bytes = None;
        assert!(!report.valid());
    }
}
