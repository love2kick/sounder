//! The mark of a running Sounder in a lock file: its process ID and its start time.
//!
//! A system uses process IDs again, so an ID alone can belong to a later process. Its name
//! does not tell enough: it can be another Sounder or one of its plugin processes. The
//! start time makes the mark unique. Its unit depends on the system, so it is only good for a
//! comparison on the same computer.

use std::fmt;

/// The process ID and the start time of a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProcessMark {
    /// The process ID.
    pub pid: u32,
    /// The start time in the unit of the system, or `None` if it is not known. The lock
    /// files of version 0.6.0 and older have none.
    start: Option<u64>,
}

impl ProcessMark {
    /// Give the mark of this process.
    pub fn own() -> Self {
        let pid = std::process::id();
        Self {
            pid,
            start: system::sounder_start(pid).flatten(),
        }
    }

    /// Read the text of a mark: the process ID, and the start time after a space.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split_whitespace();
        Some(Self {
            pid: parts.next()?.parse().ok()?,
            start: parts.next().and_then(|start| start.parse().ok()),
        })
    }

    /// Tell if the process of the mark runs and is a Sounder.
    pub fn runs(&self) -> bool {
        self.fits(system::sounder_start(self.pid))
    }

    /// Compare the mark with the process that has its ID now. `found` is `None` if there
    /// is no Sounder, and `Some(None)` if the system does not tell its start time.
    fn fits(&self, found: Option<Option<u64>>) -> bool {
        match (self.start, found) {
            (_, None) => false,
            (Some(marked), Some(Some(now))) => marked == now,
            _ => true,
        }
    }
}

impl fmt::Display for ProcessMark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.start {
            Some(start) => write!(f, "{} {start}", self.pid),
            None => write!(f, "{}", self.pid),
        }
    }
}

/// Tell if a program file or a process name is a Sounder.
#[cfg(any(windows, test))]
fn is_sounder(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or_default();
    name.get(..7)
        .is_some_and(|start| start.eq_ignore_ascii_case("sounder"))
}

#[cfg(target_os = "linux")]
mod system {
    use std::fs;

    /// Give the start time of the process `pid` in clock ticks after the start of the
    /// computer. Gives `None` if no Sounder has this ID.
    pub(super) fn sounder_start(pid: u32) -> Option<Option<u64>> {
        let name = fs::read_to_string(format!("/proc/{pid}/comm")).ok()?;
        if !name.trim_start().starts_with("sounder") {
            return None;
        }
        let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok();
        Some(stat.and_then(|stat| start_of(&stat)))
    }

    /// Read the start time from the text of `/proc/<pid>/stat`. The name of the process
    /// is in brackets and can have spaces and brackets.
    pub(super) fn start_of(stat: &str) -> Option<u64> {
        let (_, fields) = stat.rsplit_once(')')?;
        // Field 22 of the line. The first field after the name is field 3.
        fields.split_whitespace().nth(19)?.parse().ok()
    }
}

#[cfg(target_os = "macos")]
mod system {
    /// Give the start time of the process `pid` in microseconds after 1970. Gives `None`
    /// if no Sounder has this ID.
    pub(super) fn sounder_start(pid: u32) -> Option<Option<u64>> {
        let pid = i32::try_from(pid).ok()?;
        let mut name = [0_u8; 64];
        // SAFETY: the buffer is valid for the length that the call gets.
        let length = unsafe { libc::proc_name(pid, name.as_mut_ptr().cast(), name.len() as u32) };
        // 0 or less: no such process.
        if length <= 0 || !name.starts_with(b"sounder") {
            return None;
        }
        // SAFETY: all fields are numbers: zero is a correct value.
        let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        // SAFETY: the structure is valid for the size that the call gets.
        let written = unsafe {
            libc::proc_pidinfo(pid, libc::PROC_PIDTBSDINFO, 0, (&raw mut info).cast(), size)
        };
        // The system refuses the data of a process of another user.
        let known = written == size;
        Some(known.then(|| info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec))
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, WAIT_TIMEOUT};
    use windows_sys::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
    };

    /// The longest path that Windows gives, in UTF-16 units.
    const MAX_PATH_UNITS: usize = 32_768;

    /// Give the start time of the process `pid` in units of 100 ns after 1601. Gives
    /// `None` if no Sounder has this ID, or if Windows does not give access: the process
    /// then belongs to the system or to another user.
    pub(super) fn sounder_start(pid: u32) -> Option<Option<u64>> {
        let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE;
        // SAFETY: a call without pointers. A failure gives a null handle.
        let process = unsafe { OpenProcess(rights, 0, pid) };
        if process.is_null() {
            return None;
        }
        let sounder = runs(process) && program(process).is_some_and(|p| super::is_sounder(&p));
        let found = sounder.then(|| start_time(process));
        // SAFETY: the handle is open and belongs to this function.
        unsafe { CloseHandle(process) };
        found
    }

    /// Tell if the process did not end yet: a handle in another program keeps the ID of
    /// an ended process.
    fn runs(process: HANDLE) -> bool {
        // SAFETY: the handle is open. The call does not wait.
        unsafe { WaitForSingleObject(process, 0) == WAIT_TIMEOUT }
    }

    /// Give the path of the program file.
    fn program(process: HANDLE) -> Option<String> {
        let mut path = vec![0_u16; MAX_PATH_UNITS];
        let mut length = path.len() as u32;
        // SAFETY: the buffer is valid for `length` units, and the call changes `length`
        // to the number of units of the path.
        let done = unsafe {
            QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path.as_mut_ptr(), &mut length)
        };
        (done != 0).then(|| String::from_utf16_lossy(&path[..length as usize]))
    }

    fn start_time(process: HANDLE) -> Option<u64> {
        let zero = FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        };
        let (mut start, mut end, mut kernel, mut user) = (zero, zero, zero, zero);
        // SAFETY: the handle is open, and the four structures are valid to write into.
        let done =
            unsafe { GetProcessTimes(process, &mut start, &mut end, &mut kernel, &mut user) };
        (done != 0).then(|| u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod system {
    /// Tell if the process `pid` exists. This system gives no name and no start time.
    pub(super) fn sounder_start(pid: u32) -> Option<Option<u64>> {
        let pid = i32::try_from(pid).ok()?;
        // Signal 0 only checks that the process exists. EPERM: it exists, but
        // belongs to another user.
        // SAFETY: `kill` with signal 0 sends no signal and reads no memory.
        let result = unsafe { libc::kill(pid, 0) };
        let exists =
            result == 0 || std::io::Error::last_os_error().raw_os_error() == Some(libc::EPERM);
        exists.then_some(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_survives_its_text_and_reads_old_lock_files() {
        let mark = ProcessMark {
            pid: 42,
            start: Some(7_000),
        };
        assert_eq!(ProcessMark::parse(&mark.to_string()), Some(mark));
        let old = ProcessMark::parse("42\n").unwrap();
        assert_eq!((old.pid, old.start), (42, None));
        assert_eq!(ProcessMark::parse("x"), None);
        assert_eq!(ProcessMark::parse(""), None);
    }

    #[test]
    fn a_process_id_that_the_system_used_again_does_not_count() {
        let mark = ProcessMark::parse("42 7000").unwrap();
        assert!(mark.fits(Some(Some(7_000))));
        assert!(!mark.fits(Some(Some(7_001))), "a later Sounder");
        assert!(!mark.fits(None), "no Sounder");
        assert!(mark.fits(Some(None)), "the system tells no start time");
        assert!(ProcessMark::parse("42").unwrap().fits(Some(Some(7_000))));
    }

    /// The test program has the name `sounder-<hash>` on each system.
    #[test]
    fn this_process_runs_and_has_a_start_time() {
        let own = ProcessMark::own();
        assert_eq!(own.pid, std::process::id());
        assert!(own.start.is_some());
        assert_eq!(own, ProcessMark::own(), "the start time does not change");
        assert!(own.runs());
        let later = ProcessMark {
            start: own.start.map(|start| start + 1),
            ..own
        };
        assert!(!later.runs());
        // No process has this ID.
        assert!(!ProcessMark::parse("4194303").unwrap().runs());
    }

    #[test]
    fn the_program_name_decides_not_its_folder() {
        assert!(is_sounder(r"C:\Program Files\Sounder\sounder.exe"));
        assert!(is_sounder(r"D:\Sounder.EXE"));
        assert!(!is_sounder(r"C:\sounder\notepad.exe"));
        assert!(!is_sounder("sound"));
        assert!(!is_sounder(""));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_start_time_comes_after_a_name_with_brackets() {
        let stat = "7 (a) b) S 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 9876 20";
        assert_eq!(system::start_of(stat), Some(9_876));
        assert_eq!(system::start_of("7 (a) S 1"), None);
    }
}
