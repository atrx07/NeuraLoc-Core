use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek},
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256};

use super::{
    super::{
        gguf::inspect_gguf,
        image::inspect_header,
        path_grants::{reject_reparse_point, PathGrantService},
        ModelService,
    },
    Transfer,
};
use crate::{
    catalog::AssetKind,
    errors::{AppError, AppResult},
};

const RESERVE: u64 = 512 * 1024 * 1024;

pub(super) fn managed(root: &Path, kind: AssetKind) -> AppResult<PathBuf> {
    let mut dir = PathGrantService::folder(&root.to_string_lossy())?;
    let library = match kind {
        AssetKind::Gguf => "llm",
        AssetKind::Sd1 { .. } => "image",
    };
    for child in ["models", library] {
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

pub(super) fn open_partial(path: &Path, for_discard: bool) -> AppResult<Option<File>> {
    if !exists(path)? {
        return Ok(None);
    }
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            DELETE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
        };
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
        if for_discard {
            options
                .share_mode(0)
                .access_mode(DELETE | FILE_READ_ATTRIBUTES);
        }
    }
    #[cfg(not(windows))]
    let _ = for_discard;
    let file = options.open(path)?;
    let meta = file.metadata()?;
    reject_reparse_point(&meta)?;
    crate::storage::require_single_link(&file)?;
    Ok(Some(file))
}

pub(super) fn discard_partial(path: &Path, partial: Option<File>) -> AppResult<()> {
    let Some(file) = partial else {
        return if exists(path)? {
            Err(AppError::Conflict("A new partial file appeared.".into()))
        } else {
            Ok(())
        };
    };
    crate::storage::require_single_link(&file)?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            FileDispositionInfo, SetFileInformationByHandle, FILE_DISPOSITION_INFO,
        };
        let info = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: the exclusive handle stays open through the call. Mark that
        // exact file for deletion on close, without resolving its path again.
        if unsafe {
            SetFileInformationByHandle(
                file.as_raw_handle(),
                FileDispositionInfo,
                std::ptr::from_ref(&info).cast(),
                std::mem::size_of_val(&info) as u32,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let current = fs::symlink_metadata(path)?;
        let opened = file.metadata()?;
        if !current.is_file() || (current.dev(), current.ino()) != (opened.dev(), opened.ino()) {
            return Err(AppError::Conflict("Partial file changed.".into()));
        }
        fs::remove_file(path)?;
    }
    #[cfg(not(any(windows, unix)))]
    return Err(AppError::Operation(
        "Discard is unsupported on this platform.".into(),
    ));
    Ok(())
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
    crate::storage::require_single_link(&file)?;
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
    match job.entry.kind {
        AssetKind::Gguf => {
            inspect_gguf(path)?;
        }
        AssetKind::Sd1 {
            tensor_count,
            expanded_bytes,
        } => {
            file.rewind()?;
            let inspection = inspect_header(&mut file, meta.len()).map_err(|_| {
                AppError::InvalidModel("Downloaded checkpoint failed header inspection.".into())
            })?;
            if inspection.family != "SD 1.x"
                || inspection.tensor_count != tensor_count
                || inspection.expanded_bytes != expanded_bytes
            {
                return Err(AppError::InvalidModel(
                    "Checkpoint layout differs from the signed image catalog.".into(),
                ));
            }
        }
    }
    // A same-directory link publishes complete bytes atomically and never replaces another file.
    if !existing {
        fs::hard_link(path, &job.destination)?;
    }
    let destination = job.destination.to_string_lossy();
    match job.entry.kind {
        AssetKind::Gguf => {
            let grant = PathGrantService::model_file(&destination)?;
            models.index(grant, Some(digest))?;
        }
        AssetKind::Sd1 { .. } => {
            models.index_image(&destination, Some(&digest))?;
        }
    }
    drop(file);
    if exists(&job.partial)? {
        // Also finish cleanup if a previous run stopped between publishing and indexing.
        fs::remove_file(&job.partial)?;
    }
    Ok(())
}
