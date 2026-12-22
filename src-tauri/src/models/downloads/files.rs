use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use super::{
    super::{
        gguf::inspect_gguf,
        path_grants::{reject_reparse_point, PathGrantService},
        ModelService,
    },
    Transfer,
};
use crate::errors::{AppError, AppResult};

const RESERVE: u64 = 512 * 1024 * 1024;

pub(super) fn managed(root: &Path) -> AppResult<PathBuf> {
    let mut dir = PathGrantService::folder(&root.to_string_lossy())?;
    for child in ["models", "llm"] {
        dir.push(child);
        if PathGrantService::folder(&dir.to_string_lossy())? != dir {
            return Err(AppError::InvalidPath("Model folder redirected.".into()));
        }
    }
    Ok(dir)
}

#[cfg(windows)]
fn free_space(path: &Path) -> AppResult<u64> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut available = 0;
    // The UTF-16 directory is NUL terminated; the two optional outputs are unused.
    if unsafe {
        GetDiskFreeSpaceExW(
            path.as_ptr(),
            &mut available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(available)
}

#[cfg(not(windows))]
fn free_space(path: &Path) -> AppResult<u64> {
    sysinfo::Disks::new_with_refreshed_list()
        .list()
        .iter()
        .filter(|d| path.starts_with(d.mount_point()))
        .max_by_key(|d| d.mount_point().components().count())
        .map(|d| d.available_space())
        .ok_or_else(|| AppError::Operation("Cannot check model drive space.".into()))
}

pub(super) fn reserve(available: u64, remaining: u64) -> AppResult<()> {
    if available < remaining.saturating_add(RESERVE) {
        return Err(AppError::Operation(
            "Not enough disk space for the model plus a 512 MiB reserve.".into(),
        ));
    }
    Ok(())
}

pub(super) fn check_space(job: &Transfer) -> AppResult<()> {
    reserve(
        free_space(job.partial.parent().unwrap())?,
        job.entry.size_bytes - job.progress.received_bytes,
    )
}

pub(super) fn exists(path: &Path) -> AppResult<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            reject_reparse_point(&meta)?;
            if !meta.is_file() {
                return Err(AppError::InvalidPath(
                    "Expected a regular model file.".into(),
                ));
            }
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn writer(path: &Path, new: bool) -> AppResult<File> {
    let mut options = OpenOptions::new();
    options.append(true).create_new(new);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    reject_reparse_point(&file.metadata()?)?;
    #[cfg(windows)]
    let links = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // Query the open handle, not the name, before allowing writes to an existing partial.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        info.nNumberOfLinks
    };
    #[cfg(unix)]
    let links = std::os::unix::fs::MetadataExt::nlink(&file.metadata()?);
    #[cfg(any(windows, unix))]
    if links != 1 {
        return Err(AppError::InvalidPath(
            "Refusing to write a linked partial.".into(),
        ));
    }
    Ok(file)
}

pub(super) fn install(job: &Transfer, models: &ModelService, existing: bool) -> AppResult<()> {
    let path = if existing {
        &job.destination
    } else {
        &job.partial
    };
    if !exists(path)? {
        return Err(AppError::InvalidPath("Model file disappeared.".into()));
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut file = options.open(path)?;
    let meta = file.metadata()?;
    reject_reparse_point(&meta)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    let mut remaining = job.entry.size_bytes;
    if meta.len() == remaining {
        while remaining > 0 {
            let n = file.read(&mut buffer)?;
            if n == 0 || n as u64 > remaining {
                break;
            }
            hash.update(&buffer[..n]);
            remaining -= n as u64;
        }
    }
    let digest = hash
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    if remaining != 0 || digest != job.entry.sha256 {
        if existing {
            return Err(AppError::Conflict(
                "A different file occupies the model destination. It was not modified.".into(),
            ));
        }
        return Err(AppError::InvalidModel(
            "Downloaded model failed size or SHA-256 verification.".into(),
        ));
    }
    inspect_gguf(path)?;
    // A same-directory link publishes complete bytes atomically and never replaces another file.
    if !existing {
        fs::hard_link(path, &job.destination)?;
    }
    let grant = PathGrantService::model_file(&job.destination.to_string_lossy())?;
    models.index(grant, Some(digest))?;
    drop(file);
    if exists(&job.partial)? {
        // Also finish cleanup if a previous run stopped between publishing and indexing.
        fs::remove_file(&job.partial)?;
    }
    Ok(())
}
