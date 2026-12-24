use tokio::process::Child;

#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, BorrowedHandle, OwnedHandle};

// Only the caller needs the measurement handle. Keeping it out of ProcessRecord
// lets Windows release it as soon as the job completes, even with retained history.
pub struct SpawnedProcess {
    pub id: String,
    #[cfg(windows)]
    handle: Option<OwnedHandle>,
}

impl SpawnedProcess {
    pub(super) fn new(id: String, child: &Child, measure: bool) -> Self {
        #[cfg(windows)]
        let handle = child.raw_handle().filter(|_| measure).and_then(|raw| {
            // SAFETY: the newly spawned child still owns this handle. Duplicate
            // it before the supervisor can wait on the child and release it.
            unsafe { BorrowedHandle::borrow_raw(raw) }
                .try_clone_to_owned()
                .ok()
        });
        #[cfg(not(windows))]
        let _ = (child, measure);
        Self {
            id,
            #[cfg(windows)]
            handle,
        }
    }

    #[cfg(windows)]
    pub fn peak_working_set_bytes(&self) -> Option<u64> {
        use windows_sys::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        let handle = self.handle.as_ref()?;
        let size = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: size,
            ..Default::default()
        };
        // SAFETY: the handle remains owned throughout the call and counters is a
        // writable buffer of the exact type and size expected by Windows.
        let ok = unsafe { K32GetProcessMemoryInfo(handle.as_raw_handle(), &mut counters, size) };
        let bytes = counters.PeakWorkingSetSize as u64;
        (ok != 0 && (1..(1u64 << 53)).contains(&bytes)).then_some(bytes)
    }

    #[cfg(not(windows))]
    pub fn peak_working_set_bytes(&self) -> Option<u64> {
        None
    }
}
