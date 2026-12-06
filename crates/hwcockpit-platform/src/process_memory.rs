// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! How much memory a process holds, as the Windows Task Manager says it
//! (ADR-0137).
//!
//! The info page lists the programs HardwareCockpit is made of and says beside the
//! ones that are running processes what each holds now. The figure is the one
//! the Task Manager shows, so that anybody can hold the page against it. This
//! module reads it.
//!
//! # Which figure
//!
//! The **private working set**: the pages a process has to itself that are in
//! physical memory now. It is what the Task Manager's tab "Details" shows in
//! the column "Arbeitsspeicher (privater Arbeitssatz)" - "Memory (private
//! working set)" - and what its tab "Prozesse" shows per process under
//! "Arbeitsspeicher". (That tab's column is the "active" private working set,
//! which differs for one kind of process only: a suspended app of the Windows
//! store counts as nought there. None of HardwareCockpit's processes is one.)
//!
//! Windows hands it out through `GetProcessMemoryInfo` with the structure
//! `PROCESS_MEMORY_COUNTERS_EX2`, whose member `PrivateWorkingSetSize` is "the
//! current private working set size, in bytes" (Microsoft Learn,
//! `psapi.h`: "PROCESS_MEMORY_COUNTERS_EX2 structure"; the function's page
//! names the structure among the three it fills). Called here as
//! `K32GetProcessMemoryInfo`, the name the function has in `kernel32.dll`
//! since Windows 7 (the same page, Remarks), so that the service loads no
//! library for it.
//!
//! Held against Windows' own counter on 2026-10-12, on Windows 11 build
//! 26200: the performance counter "Working Set - Private" of the process
//! object (`Win32_PerfRawData_PerfProc_Process.WorkingSetPrivate`) and this
//! module's figure, read before and after it for eight processes of this
//! account. In the first round all eight were equal to the byte. In the
//! second three processes had moved between this module's two readings, by 8
//! to 86 KiB, and the counter lay within 12 KiB of the nearer one
//! (`the_figure_is_the_one_windows_counts_as_the_private_working_set` below
//! asks it again on every run). The same run settled what ADR-0137 had left
//! untried: asked about the service's process, which is LocalSystem's, a
//! program without elevation is refused - which is why the service reports
//! its own figure.
//!
//! # Not every Windows says it
//!
//! The structure's page gives as its minimum "Windows 10 22H2 with September
//! 2023 cumulative update or Windows 11 22H2 with September 2023 cumulative
//! update". It does not say what the call does on an older build when it is
//! handed the larger structure, and no such build was at hand when this was
//! written. So nothing is assumed about it: the member is set to a value no
//! process can have before the call, and a call that leaves it there, fails
//! for the larger structure alone, or reports no private page for a process
//! that has pages, is [`Unread::Unsupported`]. The older members -
//! `WorkingSetSize`, `PrivateUsage` - are other figures under other names in
//! the Task Manager and are never handed out in this one's place.

/// Why a figure could not be read.
///
/// A figure that cannot be read is missing, with the reason; it is never
/// another figure under the same name (ADR-0137).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unread {
    /// There is no such process, or it has ended.
    Gone,
    /// Windows does not let this account ask about that process.
    Refused,
    /// This Windows does not report the private working set: it is older
    /// than the September 2023 update that brought it.
    Unsupported,
    /// The call failed for a reason that is none of the above.
    Failed,
}

impl Unread {
    /// A language-neutral code for the reason, for a window to translate
    /// (NF-012).
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Gone => "gone",
            Self::Refused => "refused",
            Self::Unsupported => "unsupported",
            Self::Failed => "failed",
        }
    }
}

impl std::fmt::Display for Unread {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Gone => "the process is gone",
            Self::Refused => "Windows refused the question about that process",
            Self::Unsupported => "this Windows does not report the private working set",
            Self::Failed => "the memory counters could not be read",
        })
    }
}

#[cfg(windows)]
mod windows_calls {
    //! The calls into Windows, one operation to an `unsafe` block.

    use windows::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, STILL_ACTIVE,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX, PROCESS_MEMORY_COUNTERS_EX2,
    };
    use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
    use windows::Win32::System::Threading::{
        ALL_PROCESSOR_GROUPS, GetActiveProcessorCount, GetCurrentProcess, GetExitCodeProcess,
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    use super::Unread;

    /// What the member is set to before the call: more bytes than an address
    /// space has, so no call that filled the member leaves it there.
    const UNTOUCHED: usize = usize::MAX;

    /// A handle that is closed when dropped.
    pub(super) struct Owned(HANDLE);

    impl Owned {
        pub(super) fn handle(&self) -> HANDLE {
            self.0
        }
    }

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: the handle came from OpenProcess or
            // CreateToolhelp32Snapshot, belongs to this value alone and is
            // not used after this point.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// A moment as Windows counts it: hundreds of nanoseconds since 1601.
    fn moment(time: FILETIME) -> u64 {
        (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
    }

    /// Now, on the clock Windows stamps a process's creation with.
    pub(super) fn now() -> u64 {
        // SAFETY: takes no arguments, cannot fail and returns the structure
        // by value.
        moment(unsafe { GetSystemTimeAsFileTime() })
    }

    /// This process, as the pseudo handle that needs no closing.
    pub(super) fn own_handle() -> HANDLE {
        // SAFETY: takes no arguments, cannot fail, and what it returns is a
        // constant that is not to be closed.
        unsafe { GetCurrentProcess() }
    }

    /// Opens a process to ask about it, with the least right that answers:
    /// `PROCESS_QUERY_LIMITED_INFORMATION`, which `GetProcessMemoryInfo`,
    /// `GetProcessTimes` and `GetExitCodeProcess` all accept (Microsoft
    /// Learn: "Process Security and Access Rights").
    pub(super) fn open(process: u32) -> Result<Owned, Unread> {
        // SAFETY: the call takes an access mask, a flag and a number, and
        // returns a handle or fails; nothing is borrowed across it.
        match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process) } {
            Ok(handle) => Ok(Owned(handle)),
            // What Windows answers for a number no process has.
            Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => Err(Unread::Gone),
            Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => Err(Unread::Refused),
            Err(_) => Err(Unread::Failed),
        }
    }

    /// When Windows says a process was created, and how much processor time
    /// it has used since, kernel and user mode together - both in units of
    /// 100 ns (`GetProcessTimes`: "the amount of time that the process has
    /// executed in kernel mode" and "in user mode", Microsoft Learn).
    pub(super) fn times(process: HANDLE) -> Option<(u64, u64)> {
        let mut created = FILETIME::default();
        let mut ended = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        // SAFETY: `process` is open for the length of the call, and the four
        // pointers are to four FILETIMEs of this frame that the call writes.
        unsafe {
            GetProcessTimes(
                process,
                &raw mut created,
                &raw mut ended,
                &raw mut kernel,
                &raw mut user,
            )
        }
        .ok()?;
        Some((moment(created), moment(kernel).saturating_add(moment(user))))
    }

    /// How many logical processors the machine has, in every group.
    pub(super) fn logical_processors() -> u32 {
        // SAFETY: the call takes a group number - the one that means all of
        // them - and returns a count, nought on failure.
        unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }
    }

    /// Whether a process has ended: `GetExitCodeProcess` reports
    /// `STILL_ACTIVE` for one that has not. A question that fails counts as
    /// no: the caller then reports what it has rather than calling a process
    /// gone that may be there.
    fn ended(process: HANDLE) -> bool {
        let mut code = 0u32;
        // SAFETY: `process` is open for the length of the call, and `code`
        // is a writable u32 of this frame.
        let asked = unsafe { GetExitCodeProcess(process, &raw mut code) };
        asked.is_ok() && code != STILL_ACTIVE.0.cast_unsigned()
    }

    /// Whether Windows fills the structure from before the private working
    /// set for this process: the question that tells a Windows too old for
    /// the figure from a call that failed for another reason.
    fn answers_the_older_structure(process: HANDLE) -> bool {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        let Ok(size) = u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS_EX>()) else {
            return false;
        };
        counters.cb = size;
        // SAFETY: `counters` is a PROCESS_MEMORY_COUNTERS_EX of exactly the
        // `size` bytes passed, which begins with the members of the
        // PROCESS_MEMORY_COUNTERS the parameter is typed as; `process` is
        // open for the length of the call.
        unsafe { K32GetProcessMemoryInfo(process, (&raw mut counters).cast(), size) }.as_bool()
    }

    /// The private working set of the process a handle names, in bytes.
    #[expect(
        clippy::map_err_ignore,
        reason = "`Unread` is a code the window translates, with no room for a cause, and neither conversion can fail where a `usize` is 64 bits"
    )]
    pub(super) fn private_working_set(process: HANDLE) -> Result<u64, Unread> {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX2 {
            PrivateWorkingSetSize: UNTOUCHED,
            ..Default::default()
        };
        let size =
            u32::try_from(size_of::<PROCESS_MEMORY_COUNTERS_EX2>()).map_err(|_| Unread::Failed)?;
        counters.cb = size;
        // SAFETY: `counters` is a PROCESS_MEMORY_COUNTERS_EX2 of exactly the
        // `size` bytes passed, and the function fills as much of it as `cb`
        // allows - the structure begins with the members of the
        // PROCESS_MEMORY_COUNTERS the parameter is typed as, which is how
        // its three sizes are told apart. `process` is open for the length
        // of the call.
        let filled =
            unsafe { K32GetProcessMemoryInfo(process, (&raw mut counters).cast(), size) }.as_bool();
        if !filled {
            if ended(process) {
                return Err(Unread::Gone);
            }
            return Err(if answers_the_older_structure(process) {
                Unread::Unsupported
            } else {
                Unread::Failed
            });
        }
        let private = counters.PrivateWorkingSetSize;
        if private == UNTOUCHED {
            // The call succeeded and did not write the member: a Windows
            // that knows the structure only up to the one before.
            return Err(Unread::Unsupported);
        }
        if ended(process) {
            // A process that has ended holds nothing, and a handle to it
            // still answers - measured on 2026-10-12 with nine pages for a
            // command interpreter that had been ended and waited for, which
            // is what Windows keeps of it until the last handle is closed
            // and nothing the Task Manager lists. Asked after the counters
            // and not before, so that a process ending between the two
            // questions is caught as well.
            return Err(Unread::Gone);
        }
        if private == 0 && counters.WorkingSetSize != 0 {
            // Pages in memory and not one of them its own: no process that
            // runs is like that, since its stacks are private. A Windows
            // that cleared the member rather than filling it.
            return Err(Unread::Unsupported);
        }
        u64::try_from(private).map_err(|_| Unread::Failed)
    }

    /// The system's list of processes: each with the file name of its
    /// executable (ADR-0153).
    #[expect(
        clippy::map_err_ignore,
        reason = "`Unread` is a code the window translates, with no room for a cause; the conversion cannot fail, and a snapshot refused is `Failed` whatever Windows said"
    )]
    pub(super) fn named_listing() -> Result<Vec<(u32, String)>, Unread> {
        // SAFETY: the call takes a flag and a number - nought, which the
        // flag for a list of all processes ignores - and returns a handle or
        // fails.
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
            .map(Owned)
            .map_err(|_| Unread::Failed)?;

        let mut row = PROCESSENTRY32W {
            dwSize: u32::try_from(size_of::<PROCESSENTRY32W>()).map_err(|_| Unread::Failed)?,
            ..Default::default()
        };
        let mut listed = Vec::new();
        // SAFETY: `snapshot` is open until the end of this function, and
        // `row` is a PROCESSENTRY32W whose `dwSize` says its size, as the
        // call requires.
        let mut more = unsafe { Process32FirstW(snapshot.handle(), &raw mut row) }.is_ok();
        while more {
            // The name ends at its first nought, or fills the array.
            let length = row
                .szExeFile
                .iter()
                .position(|&unit| unit == 0)
                .unwrap_or(row.szExeFile.len());
            let name = row.szExeFile.get(..length).unwrap_or_default();
            listed.push((row.th32ProcessID, String::from_utf16_lossy(name)));
            // SAFETY: as above; the call fails when the list has no further
            // row, which ends the loop.
            more = unsafe { Process32NextW(snapshot.handle(), &raw mut row) }.is_ok();
        }
        Ok(listed)
    }
}

/// What this process holds: its private working set, in bytes.
///
/// # Errors
///
/// [`Unread::Unsupported`] on a Windows that does not report the private
/// working set, [`Unread::Failed`] where the question fails for another
/// reason.
#[cfg(windows)]
pub fn own() -> Result<u64, Unread> {
    windows_calls::private_working_set(windows_calls::own_handle())
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn own() -> Result<u64, Unread> {
    Err(Unread::Unsupported)
}

/// What the process with this number holds: its private working set, in
/// bytes.
///
/// A number names a process only for as long as that process lives, and
/// nothing here can tell a later owner from the one that was meant.
///
/// # Errors
///
/// [`Unread::Gone`] where no process has the number or it has ended,
/// [`Unread::Refused`] where Windows does not let this account open it, and
/// otherwise as [`own`].
#[cfg(windows)]
pub fn of(process: u32) -> Result<u64, Unread> {
    let opened = windows_calls::open(process)?;
    windows_calls::private_working_set(opened.handle())
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn of(process: u32) -> Result<u64, Unread> {
    let _ = process;
    Err(Unread::Unsupported)
}

// --- The programs that hold the most memory (ADR-0153) ---------------------

/// One program of the machine, as the memory's card and page list it
/// (ADR-0153): every process of one executable, summed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// The executable's file name as Windows lists the process - `editor.exe`
    /// (`PROCESSENTRY32W.szExeFile`, "the name of the executable file for the
    /// process", Microsoft Learn). Not what the program calls itself.
    pub name: String,
    /// How many of its processes were read.
    pub processes: u32,
    /// The sum of their private working sets, in bytes - the figure of
    /// [`of`] and of the Task Manager's "Arbeitsspeicher".
    pub bytes: u64,
}

/// The programs that hold the most memory, and what could not be read
/// (ADR-0153).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Programs {
    /// The first so many programs, the one holding the most first.
    pub programs: Vec<Program>,
    /// How many processes were listed and could not be read: Windows refused
    /// the question, or the call failed. Left out of every sum rather than
    /// counted as nought (ADR-0026), and said, so that a reader knows the
    /// list is of the processes that answered.
    pub unread: u32,
}

/// The rows of the system's list, each a name and what reading it gave, as
/// the programs that hold the most: grouped by name, summed, the largest
/// first, and no more than `limit` of them.
///
/// - **A name is one program whatever its case**: Windows' file names are
///   not told apart by it. The first spelling met is the one shown.
/// - **A process that ended** between the list and its reading holds
///   nothing and is not counted.
/// - **A process that could not be read** is counted in
///   [`Programs::unread`] and in no sum.
/// - **A Windows that reports the figure for nobody** - every reading
///   `Unsupported`, none read - is that reason for the whole list, not an
///   empty list: an empty list would say the machine runs nothing.
/// - Two programs that hold the same are in the order of their names, so
///   that a list that has not changed is drawn the same way twice.
fn ranked(
    rows: impl IntoIterator<Item = (String, Result<u64, Unread>)>,
    limit: usize,
) -> Result<Programs, Unread> {
    let mut grouped: std::collections::BTreeMap<String, Program> =
        std::collections::BTreeMap::new();
    let mut unread: u32 = 0;
    let mut read = false;
    let mut unsupported = false;
    for (name, figure) in rows {
        match figure {
            Ok(bytes) => {
                read = true;
                let program = grouped
                    .entry(name.to_lowercase())
                    .or_insert_with(|| Program {
                        name,
                        processes: 0,
                        bytes: 0,
                    });
                program.processes = program.processes.saturating_add(1);
                program.bytes = program.bytes.saturating_add(bytes);
            }
            Err(Unread::Gone) => {}
            Err(reason) => {
                unsupported |= reason == Unread::Unsupported;
                unread = unread.saturating_add(1);
            }
        }
    }
    if !read && unsupported {
        return Err(Unread::Unsupported);
    }
    let mut programs: Vec<Program> = grouped.into_values().collect();
    programs.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    programs.truncate(limit);
    Ok(Programs { programs, unread })
}

/// The programs of this machine that hold the most memory, no more than
/// `limit` of them (ADR-0153).
///
/// Every process of the system's list is opened and asked as [`of`] asks
/// one; the figure is therefore the one ADR-0137 held against Windows' own
/// counter. Asked from the service, which is LocalSystem and may open what an
/// ordinary account may not (measured on 2026-10-12: a program without
/// elevation is refused the service's own process). The process numbered
/// nought is not a process but the processor's idle time and is not asked.
///
/// # Errors
///
/// [`Unread::Failed`] where the system's list cannot be had;
/// [`Unread::Unsupported`] where not one process could be read and at least
/// one answered that this Windows does not report the figure. A process that
/// cannot be read is otherwise counted in [`Programs`]'s `unread`.
#[cfg(windows)]
pub fn programs(limit: usize) -> Result<Programs, Unread> {
    let listing = windows_calls::named_listing()?;
    let rows = listing
        .into_iter()
        .filter(|(process, _)| *process != 0)
        .map(|(process, name)| {
            let figure = windows_calls::open(process)
                .and_then(|opened| windows_calls::private_working_set(opened.handle()));
            (name, figure)
        });
    ranked(rows, limit)
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn programs(limit: usize) -> Result<Programs, Unread> {
    let _ = limit;
    Err(Unread::Unsupported)
}

// --- The programs that use the processor most (ADR-0155) -------------------

/// One process at a moment: what it is called, when it was created and how
/// much processor time it has used so far.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timed {
    /// The process's number.
    pub process: u32,
    /// When Windows says it was created, in units of 100 ns. With the number
    /// it names one process: a number Windows gives out again names a
    /// process created later.
    pub created: u64,
    /// The executable's file name, as for [`Program::name`].
    pub name: String,
    /// Kernel and user time together, in units of 100 ns.
    pub busy: u64,
}

/// Every process that could be read at one moment (ADR-0155).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pass {
    /// The moment, on the clock Windows stamps a creation with, in units of
    /// 100 ns.
    pub at: u64,
    /// How many logical processors the machine has: what a share is a
    /// share of.
    pub logical: u32,
    /// The processes that answered. One that did not is in no sum.
    pub processes: Vec<Timed>,
}

/// One program and its share of the whole processor (ADR-0155).
#[derive(Debug, Clone, PartialEq)]
pub struct Busy {
    /// The executable's file name, as for [`Program::name`].
    pub name: String,
    /// How many of its processes are summed.
    pub processes: u32,
    /// Its share of the whole processor over the interval, in per cent:
    /// processor time used, divided by the interval and by the logical
    /// processors - the Task Manager's column "CPU".
    pub share: f64,
}

/// The programs that used the most of the processor between two passes,
/// the busiest first and no more than `limit`.
///
/// A process counts only where it is in both passes with the same number
/// **and** the same creation - a number given out again names another
/// process, whose time so far has nothing to do with its predecessor's. A
/// process that started after `before` has no interval of its own yet and
/// is left out until the next pass (ADR-0026: missing, not nought); one that
/// ended is not in `now`. A time that went backwards, which no process
/// does, counts as nought rather than as a negative share. Without an interval,
/// or without a count of processors, there is no share: the list is empty.
#[must_use]
#[expect(
    clippy::cast_precision_loss,
    reason = "times in units of 100 ns: a week is 6e12, far under the 2^52 an f64 holds exactly"
)]
pub fn busiest(before: &Pass, now: &Pass, limit: usize) -> Vec<Busy> {
    let interval = now.at.saturating_sub(before.at);
    if interval == 0 || now.logical == 0 {
        return Vec::new();
    }
    let whole = interval as f64 * f64::from(now.logical);
    let mut grouped: std::collections::BTreeMap<String, Busy> = std::collections::BTreeMap::new();
    for process in &now.processes {
        let Some(earlier) = before
            .processes
            .iter()
            .find(|old| old.process == process.process && old.created == process.created)
        else {
            continue;
        };
        let used = process.busy.saturating_sub(earlier.busy);
        let program = grouped
            .entry(process.name.to_lowercase())
            .or_insert_with(|| Busy {
                name: process.name.clone(),
                processes: 0,
                share: 0.0,
            });
        program.processes = program.processes.saturating_add(1);
        program.share += used as f64 / whole * 100.0;
    }
    let mut programs: Vec<Busy> = grouped.into_values().collect();
    programs.sort_by(|a, b| {
        b.share
            .total_cmp(&a.share)
            .then_with(|| a.name.cmp(&b.name))
    });
    programs.truncate(limit);
    programs
}

/// Every process's processor time now (ADR-0155): one pass over the
/// system's list, each process opened and asked as [`of`] asks one. The
/// process numbered nought is the processor's idle time and not a process;
/// it is not asked.
///
/// # Errors
///
/// [`Unread::Failed`] where the system's list cannot be had. A process that
/// cannot be opened or asked is left out of the pass, not an error.
#[cfg(windows)]
pub fn pass() -> Result<Pass, Unread> {
    let at = windows_calls::now();
    let listing = windows_calls::named_listing()?;
    let processes = listing
        .into_iter()
        .filter(|(process, _)| *process != 0)
        .filter_map(|(process, name)| {
            let opened = windows_calls::open(process).ok()?;
            let (created, busy) = windows_calls::times(opened.handle())?;
            Some(Timed {
                process,
                created,
                name,
                busy,
            })
        })
        .collect();
    Ok(Pass {
        at,
        logical: windows_calls::logical_processors(),
        processes,
    })
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn pass() -> Result<Pass, Unread> {
    Err(Unread::Unsupported)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_reason_has_a_code_and_a_sentence_of_its_own() {
        let reasons = [
            Unread::Gone,
            Unread::Refused,
            Unread::Unsupported,
            Unread::Failed,
        ];
        for (index, reason) in reasons.iter().enumerate() {
            for other in &reasons[index + 1..] {
                assert_ne!(reason.code(), other.code());
                assert_ne!(reason.to_string(), other.to_string());
            }
            assert!(
                reason
                    .code()
                    .chars()
                    .all(|letter| letter.is_ascii_lowercase()),
                "{}",
                reason.code()
            );
        }
    }

    /// A megabyte as the Task Manager counts one.
    #[cfg(windows)]
    const MIB: u64 = 1024 * 1024;

    #[test]
    #[cfg(windows)]
    fn this_process_holds_a_plausible_amount() {
        let held = own().expect("Windows 10 22H2 or 11 22H2 with the update of September 2023");
        // A test binary with nothing loaded holds a few hundred kilobytes of
        // its own at the least, and nothing here allocates a gigabyte.
        assert!(held > 100 * 1024, "{held} bytes");
        assert!(held < 1024 * MIB, "{held} bytes");
        // Whole pages, and Windows has none smaller than four kilobytes.
        assert_eq!(held % 4096, 0, "{held} bytes");
        // And asked by number it is the same process: the two readings are
        // a moment apart, so near each other and not equal.
        let by_number = of(std::process::id()).expect("this process, by its number");
        assert!(
            held.abs_diff(by_number) < 16 * MIB,
            "{held} and {by_number}"
        );
    }

    #[test]
    #[cfg(windows)]
    fn memory_this_process_touches_shows_in_its_figure() {
        let before = own().expect("the own figure");
        // Sixty-four megabytes, every page written so that each is in the
        // working set and private.
        let mut block = vec![0u8; 64 * 1024 * 1024];
        for page in block.chunks_mut(4096) {
            page[0] = 1;
        }
        let with = own().expect("the own figure");
        assert!(
            with >= before + 48 * MIB,
            "{before} bytes before, {with} with 64 MiB touched"
        );
        // Still read after the measurement, so the block is alive for it.
        assert_eq!(
            block
                .iter()
                .step_by(4096)
                .map(|&b| u64::from(b))
                .sum::<u64>(),
            16 * 1024
        );
        block.clear();
    }

    #[test]
    #[cfg(windows)]
    fn a_number_no_process_has_names_nothing() {
        // The highest multiple of four: Windows numbers processes in fours,
        // from the bottom.
        assert_eq!(of(u32::MAX - 3), Err(Unread::Gone));
    }

    /// A child that stays until its input is closed: the command
    /// interpreter, waiting for a line nobody writes.
    #[cfg(windows)]
    fn waiting_child() -> std::process::Child {
        std::process::Command::new("cmd")
            .args(["/d", "/c", "set /p line="])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("the command interpreter")
    }

    /// What Windows itself counts as the private working set of a process:
    /// the raw performance counter "Working Set - Private".
    #[cfg(windows)]
    fn counted_by_windows(process: u32) -> Option<u64> {
        let asked = std::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                &format!(
                    "(Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter 'IDProcess = {process}').WorkingSetPrivate"
                ),
            ])
            .stdin(std::process::Stdio::null())
            .output()
            .ok()?;
        String::from_utf8_lossy(&asked.stdout).trim().parse().ok()
    }

    /// The comparison ADR-0137 asks for, as far as a test can make it: the
    /// figure read here against the one Windows publishes under the name
    /// "Working Set - Private", for a process that does nothing in between.
    ///
    /// The two are read a moment apart and by different roads, so they are
    /// held to a megabyte of each other and not to the byte. Where the
    /// counter cannot be asked - no PowerShell, performance counters switched
    /// off - there is nothing to hold the figure against, and the test says
    /// so rather than failing for the machine's sake.
    #[test]
    #[cfg(windows)]
    #[expect(
        clippy::print_stderr,
        reason = "a test that could not make its comparison says so where the run shows it"
    )]
    fn the_figure_is_the_one_windows_counts_as_the_private_working_set() {
        let mut child = waiting_child();
        let number = child.id();
        // Let the child come to rest: it has just been started.
        std::thread::sleep(std::time::Duration::from_millis(500));

        let before = of(number).expect("the child's figure");
        let counted = counted_by_windows(number);
        let after = of(number).expect("the child's figure");

        child.kill().expect("the child can be ended");
        child.wait().expect("the child ends");

        let Some(counted) = counted else {
            eprintln!("the performance counter could not be asked; nothing to compare with");
            return;
        };
        let nearest = before.abs_diff(counted).min(after.abs_diff(counted));
        assert!(
            nearest <= MIB,
            "read {before} and {after} bytes, Windows counts {counted}"
        );
    }

    /// A row of the system's list, for [`ranked`].
    fn row(name: &str, figure: Result<u64, Unread>) -> (String, Result<u64, Unread>) {
        (name.to_owned(), figure)
    }

    #[test]
    fn the_processes_of_one_program_are_one_row_whatever_the_case_of_its_name() {
        let ranked = ranked(
            [
                row("editor.exe", Ok(500)),
                row("MsMpEng.exe", Ok(400)),
                row("Editor.exe", Ok(240)),
                row("editor.exe", Ok(210)),
            ],
            10,
        )
        .expect("a list");
        assert_eq!(
            ranked.programs,
            vec![
                Program {
                    name: "editor.exe".to_owned(),
                    processes: 3,
                    bytes: 950,
                },
                Program {
                    name: "MsMpEng.exe".to_owned(),
                    processes: 1,
                    bytes: 400,
                },
            ]
        );
        assert_eq!(ranked.unread, 0);
    }

    #[test]
    fn the_largest_come_first_and_no_more_than_were_asked_for() {
        let ranked = ranked(
            [
                row("a.exe", Ok(1)),
                row("b.exe", Ok(30)),
                row("c.exe", Ok(20)),
                row("d.exe", Ok(20)),
            ],
            3,
        )
        .expect("a list");
        let names: Vec<&str> = ranked.programs.iter().map(|p| p.name.as_str()).collect();
        // c and d hold the same and stand in the order of their names.
        assert_eq!(names, ["b.exe", "c.exe", "d.exe"]);
    }

    #[test]
    fn a_process_that_cannot_be_read_is_counted_and_in_no_sum() {
        let ranked = ranked(
            [
                row("svchost.exe", Ok(100)),
                row("svchost.exe", Err(Unread::Refused)),
                row("lsass.exe", Err(Unread::Failed)),
                row("gone.exe", Err(Unread::Gone)),
            ],
            10,
        )
        .expect("a list");
        assert_eq!(
            ranked.programs,
            vec![Program {
                name: "svchost.exe".to_owned(),
                processes: 1,
                bytes: 100,
            }]
        );
        // The refused and the failed one; the one that ended held nothing.
        assert_eq!(ranked.unread, 2);
    }

    #[test]
    fn a_windows_that_reports_the_figure_for_nobody_is_that_reason_and_not_an_empty_list() {
        assert_eq!(
            ranked(
                [
                    row("a.exe", Err(Unread::Unsupported)),
                    row("b.exe", Err(Unread::Refused)),
                ],
                5,
            ),
            Err(Unread::Unsupported)
        );
        // One that is read is a list, with the rest said as unread.
        let ranked = ranked(
            [row("a.exe", Err(Unread::Unsupported)), row("b.exe", Ok(7))],
            5,
        )
        .expect("a list");
        assert_eq!(ranked.programs.len(), 1);
        assert_eq!(ranked.unread, 1);
    }

    /// The test's own process is a program of the machine, and the list
    /// finds it with a figure - asked of Windows, not made up. Without
    /// elevation not every process answers, which is what `unread` is for.
    #[test]
    #[cfg(windows)]
    fn the_list_of_this_machine_holds_this_test_with_its_figure() {
        let own = std::env::current_exe().expect("this test's executable");
        let file = own
            .file_name()
            .and_then(|name| name.to_str())
            .expect("a file name")
            .to_lowercase();
        let listed = programs(usize::MAX).expect("the list of this machine");
        let mine = listed
            .programs
            .iter()
            .find(|program| program.name.to_lowercase() == file)
            .expect("this test among the programs");
        assert!(mine.processes >= 1);
        assert!(mine.bytes > 0);
        // Sorted, the largest first.
        assert!(
            listed
                .programs
                .windows(2)
                .all(|pair| pair[0].bytes >= pair[1].bytes)
        );
    }

    /// A process of a pass: number, creation, name, time so far.
    fn timed(process: u32, created: u64, name: &str, busy: u64) -> Timed {
        Timed {
            process,
            created,
            name: name.to_owned(),
            busy,
        }
    }

    /// A pass of a machine with four logical processors at `at`.
    fn pass_at(at: u64, processes: Vec<Timed>) -> Pass {
        Pass {
            at,
            logical: 4,
            processes,
        }
    }

    #[test]
    fn a_share_is_of_the_whole_processor_over_the_interval() {
        // Ten seconds, four processors: one processor kept busy for all of
        // them is a quarter of the whole, as the Task Manager counts.
        let before = pass_at(
            0,
            vec![timed(10, 1, "busy.exe", 500), timed(11, 1, "idle.exe", 0)],
        );
        let now = pass_at(
            100_000_000,
            vec![
                timed(10, 1, "busy.exe", 100_000_500),
                timed(11, 1, "idle.exe", 0),
            ],
        );
        let busiest = busiest(&before, &now, 10);
        assert_eq!(busiest.len(), 2);
        assert_eq!(busiest[0].name, "busy.exe");
        assert!(
            (busiest[0].share - 25.0).abs() < 1e-9,
            "{}",
            busiest[0].share
        );
        assert!(busiest[1].share.abs() < 1e-9);
    }

    #[test]
    fn the_processes_of_one_program_are_summed_and_the_busiest_come_first() {
        let before = pass_at(
            0,
            vec![
                timed(1, 1, "editor.exe", 0),
                timed(2, 1, "Editor.exe", 0),
                timed(3, 1, "dwm.exe", 0),
                timed(4, 1, "a.exe", 0),
            ],
        );
        let now = pass_at(
            40,
            vec![
                timed(1, 1, "editor.exe", 10),
                timed(2, 1, "Editor.exe", 10),
                timed(3, 1, "dwm.exe", 30),
                timed(4, 1, "a.exe", 1),
            ],
        );
        let busiest = busiest(&before, &now, 2);
        let names: Vec<(&str, u32)> = busiest
            .iter()
            .map(|b| (b.name.as_str(), b.processes))
            .collect();
        // 20 of 160 and 30 of 160; a.exe is the third and not asked for.
        assert_eq!(names, [("dwm.exe", 1), ("editor.exe", 2)]);
    }

    #[test]
    fn a_process_not_in_both_passes_with_the_same_creation_has_no_share_yet() {
        let before = pass_at(0, vec![timed(7, 1, "old.exe", 1_000)]);
        // Number 7 is now another process, created later; 8 is new.
        let now = pass_at(
            40,
            vec![timed(7, 5, "new.exe", 20), timed(8, 6, "fresh.exe", 30)],
        );
        assert_eq!(busiest(&before, &now, 10), [] as [Busy; 0]);
    }

    #[test]
    fn without_an_interval_or_a_count_of_processors_there_is_no_share() {
        let one = pass_at(5, vec![timed(1, 1, "a.exe", 10)]);
        assert_eq!(busiest(&one, &one, 10), [] as [Busy; 0]);
        let mut later = pass_at(50, vec![timed(1, 1, "a.exe", 20)]);
        later.logical = 0;
        assert_eq!(busiest(&one, &later, 10), [] as [Busy; 0]);
        // And a time that went backwards is nought, not a negative share.
        let back = pass_at(50, vec![timed(1, 1, "a.exe", 3)]);
        assert!(busiest(&one, &back, 10)[0].share.abs() < f64::EPSILON);
    }

    /// This test keeps a processor busy between two passes, and the list
    /// finds its own program among the busy ones - read from Windows.
    #[test]
    #[cfg(windows)]
    fn a_program_that_keeps_a_processor_busy_has_a_share() {
        let own = std::env::current_exe().expect("this test's executable");
        let file = own
            .file_name()
            .and_then(|name| name.to_str())
            .expect("a file name")
            .to_lowercase();
        let before = pass().expect("a pass");
        assert!(before.logical > 0);
        let until = std::time::Instant::now() + std::time::Duration::from_millis(600);
        let mut spun: u64 = 0;
        while std::time::Instant::now() < until {
            spun = std::hint::black_box(spun.wrapping_add(1));
        }
        let now = pass().expect("a pass");
        let busiest = busiest(&before, &now, usize::MAX);
        let mine = busiest
            .iter()
            .find(|program| program.name.to_lowercase() == file)
            .expect("this test among the programs");
        // At least a tenth of one processor's share: the spin kept one busy
        // for most of the interval.
        let floor = 10.0 / f64::from(now.logical);
        assert!(
            mine.share > floor,
            "{} of the whole, floor {floor}",
            mine.share
        );
    }
}
