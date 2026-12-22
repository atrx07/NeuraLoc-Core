mod detector;
mod types;

pub use detector::HardwareService;
#[cfg(test)]
pub(crate) use types::CpuInfo;
pub use types::{HardwareSnapshot, MemoryInfo};
