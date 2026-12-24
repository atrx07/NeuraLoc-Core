mod database;
mod migrations;

pub use database::Database;

use crate::errors::{AppError, AppResult};

pub(crate) fn require_single_link(file: &std::fs::File) -> AppResult<()> {
    #[cfg(windows)]
    let links = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // Query the open handle so a path replacement cannot redirect this check.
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
            "Expected a file with a single link.".into(),
        ));
    }
    Ok(())
}
