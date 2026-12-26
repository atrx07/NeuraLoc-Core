mod image;
mod repository;
mod service;
mod types;

pub const LLAMA_CPP_CPU_PACKAGE_ID: &str = "llama.cpp-b9986-windows-x86_64-cpu";
pub const SD_CPU_PACKAGE_ID: &str = "stable-diffusion.cpp-9c4cbc6-windows-x86_64-cpu";
pub const SD_VULKAN_PACKAGE_ID: &str = "stable-diffusion.cpp-9c4cbc6-windows-x86_64-vulkan";

pub use image::{ImageBackend, VulkanDevice};
pub use service::EnginePackageService;
pub use types::{
    EnginePackageIdRequest, EnginePackageManifest, EnginePackageRecord, EnginePackageState,
    EnginePackageStatus, ImportEnginePackageRequest, InstalledPackageFile,
};
