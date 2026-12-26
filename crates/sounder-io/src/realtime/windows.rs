//! Real-time priority on Windows: the Multimedia Class Scheduler Service (MMCSS).
//!
//! The task "Pro Audio" of MMCSS is the usual way for audio programs: the threads run
//! before all normal threads, and the service keeps a part of the CPU for the rest of the
//! system. `cpal` does it only with its feature `realtime`, without a choice for the user and
//! without an answer. Sounder does not use this feature.

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
use windows_sys::core::w;

/// Put the calling thread into the task "Pro Audio". The end of the thread ends it.
///
/// Does not allocate in the program.
///
/// # Errors
///
/// Gives the error code of Windows.
pub(super) fn raise() -> Result<(), u32> {
    let mut task = 0;
    // SAFETY: the name is a constant that ends with 0, and `task` is valid to write into.
    let handle = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task) };
    if handle.is_null() {
        // SAFETY: a call without arguments.
        return Err(unsafe { GetLastError() });
    }
    Ok(())
}
