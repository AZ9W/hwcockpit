// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Directories only the service may change, and files it may believe.
//!
//! `%ProgramData%\HardwareCockpit` is where a service running as LocalSystem keeps
//! its configuration, the saved original state of the hardware and its logs
//! (`docs/02-architecture/data-model.md`, section 7). `%ProgramData%` itself
//! lets every user create files and folders in it, and a folder made inside
//! it with nothing further said inherits exactly that. A standard user could
//! then put a configuration there before the service writes one, or a saved
//! hardware state it would write back to the chip, or turn `logs` into a
//! junction so that the service writes its log wherever the junction points.
//!
//! So the service makes its folders what the data model says they are before
//! it writes into them:
//!
//! - **owned by the administrators**, so that nobody else can hand
//!   themselves the rights back;
//! - **a protected access list** - SYSTEM and the administrators may do
//!   anything, users may at most read, and in the data directory itself only
//!   the folder, not what is made in it (ADR-0265) - that inherits nothing
//!   from the parent;
//! - **no junctions and no links**: a folder that is one is refused, not
//!   followed.
//!
//! Everything happens through a handle opened without following reparse
//! points. Checking a path and then setting rights on the same path would
//! leave a gap in which the path could be exchanged for a junction - and the
//! rights of whatever it pointed to would be the ones changed.
//!
//! A folder that is already there is opened at first only to read its owner
//! (`READ_CONTROL`). One that belongs to SYSTEM or the administrators is
//! opened a second time with the rights to change it - held to be the same
//! folder by its volume and file index while the first handle is still open -
//! and set as above ([`Secured::Kept`]). One that belongs to somebody else is
//! **not written to at all** and reported as [`Secured::TakenOver`] (decided on
//! 2026-11-14): an access list set on it is handed down into whatever that
//! somebody put inside - through a hard link there, onto a file somewhere else
//! entirely, with the service's rights. The caller moves such a folder aside
//! and makes it afresh. Files are judged by [`open_trusted`] before they are
//! read, through the handle they are read with.

use std::path::Path;

use crate::PlatformError;

/// Who may read a folder besides SYSTEM and the administrators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Readers {
    /// Nobody - the saved hardware state, for instance.
    Nobody,
    /// Every user may open the folder and list what is in it, and read
    /// nothing made in it: their entry applies to the folder alone and is
    /// handed down to nothing inside. The data directory itself, so that
    /// `logs` can be found in the Explorer while the configuration beside it
    /// stays the administrators' (ADR-0265).
    Listing,
    /// Every user may read, nobody but the service and administrators write.
    Users,
}

/// What securing a folder found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Secured {
    /// It did not exist and was created already protected.
    Created,
    /// It existed and belonged to SYSTEM or the administrators; its rights
    /// were set again.
    Kept,
    /// It existed and belonged to somebody else, and was left exactly as it
    /// was - owner, access list and whatever was put into it: nothing is set
    /// in another account's folder. Not protected, and not a folder to
    /// write into. Also a folder whose access list gives this process
    /// nothing, not even the right to read its owner: whoever made it, it is
    /// not one this process can use (ADR-0260).
    TakenOver,
}

/// Why a file may not be believed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Distrust {
    /// It is a junction or a symbolic link.
    ReparsePoint,
    /// It has more than one name. A hard link shares the owner of whatever it
    /// points to, so its owner says nothing about who made the link.
    Linked,
    /// It belongs to another account, named by its SID.
    Owner(String),
    /// It is a folder where a file was expected, or the other way round.
    Kind,
}

impl std::fmt::Display for Distrust {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ReparsePoint => f.write_str("it is a junction or a symbolic link"),
            Self::Linked => f.write_str("it is a hard link"),
            Self::Owner(sid) => write!(f, "it belongs to {sid}"),
            Self::Kind => f.write_str("it is not what was expected - a folder or a file"),
        }
    }
}

/// The access list of each kind of folder, as SDDL.
///
/// `P` protects it: nothing is inherited from the parent. `OICI` hands each
/// entry down to files and folders inside; an entry without it applies to
/// the folder alone. `FA` is full access, `0x1200a9` read and execute - for
/// a folder, opening it and listing what is in it.
fn access_list(readers: Readers) -> &'static str {
    match readers {
        Readers::Nobody => "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)",
        // The users' entry without `OICI` (ADR-0265): a file
        // made in the folder - `config.json`, the copy of an older format -
        // takes the entries of SYSTEM and the administrators and nothing for
        // the users.
        Readers::Listing => "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;;0x1200a9;;;BU)",
        Readers::Users => "D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;0x1200a9;;;BU)",
    }
}

/// The descriptor a folder is set to, as SDDL: with the administrators as
/// its owner for the service, or - for a test without elevation, which may
/// not hand its folder to the administrators - with full rights for whoever
/// owns it (`OW`), as `secure_directory_for_tests` says.
fn wanted_descriptor(readers: Readers, own: bool) -> String {
    if own {
        format!("O:BA{}", access_list(readers))
    } else {
        format!("{}(A;OICI;FA;;;OW)", access_list(readers))
    }
}

/// Makes a folder what the data model says it is: owned by the
/// administrators, with the protected access list for `readers`.
///
/// Creates it if it is missing. Refuses a junction or a link, and anything
/// that is not a folder. A folder that is there and belongs to another
/// account is left as it is and reported as [`Secured::TakenOver`]; it is not
/// protected then. Needs a token that may make the administrators the owner -
/// the service's, or an elevated one; without it this fails and changes
/// nothing.
///
/// # Errors
///
/// [`PlatformError::Refused`] when the path is a junction or a symbolic link,
/// or not a folder. [`PlatformError::Call`] when the wanted descriptor cannot
/// be built, the folder can be neither created nor opened, its facts or its
/// owner cannot be read, or - for a folder of SYSTEM or the administrators -
/// it cannot be opened again to be changed, or the new owner and access list
/// cannot be set: without the right to make the administrators the owner,
/// typically.
#[cfg(windows)]
pub fn secure_directory(path: &Path, readers: Readers) -> Result<Secured, PlatformError> {
    imp::secure(path, readers, true)
}

/// The same for tests, which run without elevation.
///
/// Two differences, both of which a test needs and the service must never
/// have: the owner is left as it is, and the owner is given full rights
/// (`OW`) - without them an account that is not an administrator could
/// neither create anything in the folder nor remove it again. Everything
/// else - the protected list, the refused junctions, what is reported - is
/// exactly as in [`secure_directory`].
///
/// Not in a build of the service: only this crate's own tests and those of a
/// crate that asks for the feature `test-support` - which `hwcockpitd` does as
/// a dev-dependency - have it. It used to be `pub` in every build,
/// hidden from the documentation and not from anybody calling it.
///
/// # Errors
///
/// As [`secure_directory`], except that the owner is never set.
#[cfg(all(windows, any(test, feature = "test-support")))]
pub fn secure_directory_for_tests(path: &Path, readers: Readers) -> Result<Secured, PlatformError> {
    imp::secure(path, readers, false)
}

/// Whether a folder is the service's: SYSTEM or the administrators own it,
/// and it is a folder, not a junction or a link - judged through a handle
/// that does not follow links (ADR-0260).
///
/// What a run that only reads asks before it believes a file in the folder:
/// a file keeps its owner when it is moved, so a file the administrators own
/// says nothing about who put it into a folder another account made. Only
/// SYSTEM and the administrators can make a folder theirs, and nobody else
/// can move one of theirs away. Anything that cannot be told - a folder
/// that is missing, refuses to be read, or whose owner cannot be read - is
/// no.
#[cfg(windows)]
#[must_use]
pub fn owned_by_the_service(path: &Path) -> bool {
    imp::owned_by_the_service(path)
}

/// What lets an account other than SYSTEM, the administrators and
/// TrustedInstaller change what lies at `path` - the file, or a folder and
/// what is in it - in words, or `None` where nothing does (ADR-0040).
///
/// Judged through a handle that does not follow links: a junction or link
/// is an answer of its own. Then the owner, who may always change the access
/// list, and every entry of the access list that applies to the path itself
/// and grants a right to write, append, delete, delete inside, or change the
/// owner or the list. Entries that only deny take nothing away from the
/// answer: they cannot grant. An entry of a kind this does not read is
/// counted as one that grants.
///
/// # Errors
///
/// [`PlatformError::Call`] when the path cannot be opened, or its owner and
/// access list cannot be read.
#[cfg(windows)]
pub fn changeable_by_others(path: &Path) -> Result<Option<String>, PlatformError> {
    imp::changeable_by_others(path)
}

/// A file opened to be read, judged through the handle it is read with.
#[derive(Debug)]
pub enum Opened {
    /// It belongs to SYSTEM, the administrators or this process's own
    /// account, and it is an ordinary file - open, to be read from here.
    Trusted(std::fs::File),
    /// There is no such file.
    Missing,
    /// It is there, and why it may not be believed. Not opened for reading.
    Untrusted(Distrust),
}

/// Opens a file, judges whether it may be believed, and hands back the open
/// file to read.
///
/// One handle for both. This replaces a `trust_file` that judged and closed. Judging by one handle and reading by the path again
/// leaves a moment in which the file can be swapped for another - a link, or
/// one somebody else owns - and the second one is what gets read. The file is
/// opened as itself, never what a link points to.
///
/// # Errors
///
/// [`PlatformError::Call`] when the file is there and cannot be opened, or its
/// facts, its owner or this process's own account cannot be had. A missing
/// file is [`Opened::Missing`] and one that may not be believed is
/// [`Opened::Untrusted`], neither an error.
#[cfg(windows)]
pub fn open_trusted(path: &Path) -> Result<Opened, PlatformError> {
    imp::open_trusted(path)
}

/// Removes a junction or a symbolic link at `path` - the link itself, never
/// what it points to (ADR-0221).
///
/// Judged and removed through one handle, opened as the link: what is found
/// to be a link is what is removed, and a folder put in its place meanwhile is
/// never touched. Anything that is not a link is left as it is.
///
/// `true` where a link was removed, `false` where there was nothing at `path`
/// or something that is not a link.
///
/// # Errors
///
/// [`PlatformError::Call`] when the path is there and cannot be opened, its
/// facts cannot be had, or the removal is refused.
#[cfg(windows)]
pub fn remove_link(path: &Path) -> Result<bool, PlatformError> {
    imp::remove_link(path)
}

/// Creates a new file at `path` for writing, and makes sure it lies there and
/// not wherever a junction or link on the way points.
///
/// For a process with more rights than whoever chose the folder: the elevated
/// detailed report writes into the user's temporary folder. Never a file that
/// is there already, so a link at the file's own name is refused by the
/// creation. A junction put in place of a folder further up is not - the
/// creation follows it - so the open file is asked where it really lies
/// (`GetFinalPathNameByHandleW`) and that is compared with the path asked
/// for, made absolute and with every short name expanded. Where the two
/// differ the file is deleted through the same handle, before anything is
/// written into it, and the call fails.
///
/// A folder that legitimately lies behind a link - a profile moved to
/// another drive by a junction - fails the same way: from the handle, the two
/// cannot be told apart.
///
/// # Errors
///
/// [`PlatformError::Call`] when the file cannot be created - it is there
/// already, or the folder is missing - and [`PlatformError::Refused`] when it
/// lay somewhere else or where it lies could not be learned; it is gone
/// again then.
#[cfg(windows)]
pub fn create_new_where_asked(path: &Path) -> Result<std::fs::File, PlatformError> {
    imp::create_new_where_asked(path)
}

/// Outside Windows a new file, never one that is there already (ADR-0002).
///
/// # Errors
///
/// [`PlatformError::Call`] when the file cannot be created.
#[cfg(not(windows))]
pub fn create_new_where_asked(path: &Path) -> Result<std::fs::File, PlatformError> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|source| PlatformError::Call {
            call: "open",
            source,
        })
}

/// Whether two paths Windows gave name the same place: the prefix `\\?\`
/// that only says how the path is parsed set aside, and without regard to
/// case, as the file system compares names.
#[cfg(windows)]
fn same_place(one: &str, other: &str) -> bool {
    fn plain(path: &str) -> String {
        let path = path.trim_end_matches('\\');
        let path = path.strip_prefix(r"\\?\UNC\").map_or_else(
            || path.strip_prefix(r"\\?\").unwrap_or(path).to_owned(),
            |share| format!(r"\\{share}"),
        );
        path.to_uppercase()
    }
    plain(one) == plain(other)
}

/// The access list of a path as SDDL, for tests and for diagnosis.
///
/// # Errors
///
/// [`PlatformError::Call`] when the path cannot be opened, its access list
/// cannot be read, or it cannot be turned into SDDL.
#[cfg(windows)]
pub fn access_of(path: &Path) -> Result<String, PlatformError> {
    imp::access_of(path)
}

/// Puts `from` in the place of `to`, and waits until the file system says it
/// is done.
///
/// The last step of writing a file that must survive the power going out:
/// write the new content beside the old name, flush it to the disk, then swap
/// the names. `std::fs::rename` does the swap on Windows too, but it returns
/// as soon as the file system has noted the change - not once the disk has it.
/// A machine that loses power in between can come up with the new name
/// pointing at nothing, which for `config.json` means the configuration is
/// gone.
///
/// `MOVEFILE_WRITE_THROUGH` is the difference: the call does not return until
/// the change is on the disk. `MOVEFILE_REPLACE_EXISTING` is what
/// `std::fs::rename` asks for as well, so the swap itself behaves as before.
///
/// Flushing the **content** is the caller's half and happens before this
/// (`hwcockpitd::folders::write_fresh`). Both halves are needed: a flushed file
/// under a name that never arrived is as lost as an arrived name over content
/// that never reached the disk.
///
/// # Errors
///
/// [`PlatformError::Call`] when `MoveFileExW` refuses the move - `from`
/// missing, say, which leaves `to` as it was.
#[cfg(windows)]
pub fn replace_through(from: &Path, to: &Path) -> Result<(), PlatformError> {
    imp::replace_through(from, to)
}

/// Outside Windows the ordinary rename, which is all there is (ADR-0002).
#[cfg(not(windows))]
pub fn replace_through(from: &Path, to: &Path) -> Result<(), PlatformError> {
    std::fs::rename(from, to).map_err(|source| PlatformError::Call {
        call: "rename",
        source,
    })
}

/// Outside Windows a symbolic link is removed by its name (ADR-0002).
///
/// # Errors
///
/// [`PlatformError::Call`] when the link cannot be removed.
#[cfg(not(windows))]
pub fn remove_link(path: &Path) -> Result<bool, PlatformError> {
    match std::fs::symlink_metadata(path) {
        Ok(found) if found.file_type().is_symlink() => std::fs::remove_file(path)
            .map(|()| true)
            .map_err(|source| PlatformError::Call {
                call: "remove_file",
                source,
            }),
        _ => Ok(false),
    }
}

/// Outside Windows there are no owners to ask: a folder that is no link
/// (ADR-0002).
#[cfg(not(windows))]
#[must_use]
pub fn owned_by_the_service(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| found.is_dir())
}

/// Outside Windows there are no access lists to read (ADR-0002).
///
/// # Errors
///
/// Never.
#[cfg(not(windows))]
pub fn changeable_by_others(_path: &Path) -> Result<Option<String>, PlatformError> {
    Ok(None)
}

/// Folders - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn secure_directory(path: &Path, _readers: Readers) -> Result<Secured, PlatformError> {
    std::fs::create_dir_all(path).map_err(|source| PlatformError::Call {
        call: "create_dir_all",
        source,
    })?;
    Ok(Secured::Kept)
}

/// Files - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn open_trusted(path: &Path) -> Result<Opened, PlatformError> {
    match std::fs::File::open(path) {
        Ok(file) => Ok(Opened::Trusted(file)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Opened::Missing),
        Err(_) => Err(PlatformError::Refused {
            path: path.display().to_string(),
            reason: "it could not be opened",
        }),
    }
}

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND,
        ERROR_PATH_NOT_FOUND, GENERIC_ALL, GENERIC_WRITE, HANDLE, HLOCAL, LocalFree,
    };
    use windows::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
        ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
        SE_FILE_OBJECT, SetSecurityInfo,
    };
    use windows::Win32::Security::{
        ACCESS_ALLOWED_ACE, ACE_HEADER, ACL, DACL_SECURITY_INFORMATION, EqualSid, GetAce,
        GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, INHERIT_ONLY_ACE, IsWellKnownSid,
        OBJECT_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION,
        PROTECTED_DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
        TOKEN_QUERY, TOKEN_USER, TokenUser, WinBuiltinAdministratorsSid, WinCreatorOwnerRightsSid,
        WinLocalSystemSid,
    };
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, CreateDirectoryW, CreateFileW, DELETE, FILE_APPEND_DATA,
        FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DELETE_CHILD,
        FILE_DISPOSITION_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_GENERIC_WRITE, FILE_NAME_NORMALIZED, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE,
        FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_DATA, FileDispositionInfo,
        GETFINALPATHNAMEBYHANDLE_FLAGS, GetFileInformationByHandle, GetFinalPathNameByHandleW,
        GetLongPathNameW, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
        OPEN_EXISTING, READ_CONTROL, SetFileInformationByHandle, VOLUME_NAME_DOS, WRITE_DAC,
        WRITE_OWNER,
    };
    use windows::Win32::System::SystemServices::{
        ACCESS_ALLOWED_ACE_TYPE, ACCESS_ALLOWED_CALLBACK_ACE_TYPE,
        ACCESS_ALLOWED_CALLBACK_OBJECT_ACE_TYPE, ACCESS_ALLOWED_OBJECT_ACE_TYPE,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::core::{PCWSTR, PWSTR};

    use super::{Distrust, Opened, Readers, Secured, wanted_descriptor};
    use crate::PlatformError;

    /// A path as Windows wants it: wide and null-terminated.
    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn failed(call: &'static str, error: windows::core::Error) -> PlatformError {
        PlatformError::Call {
            call,
            source: std::io::Error::from(error),
        }
    }

    /// See [`super::remove_link`].
    pub(super) fn remove_link(path: &Path) -> Result<bool, PlatformError> {
        let handle = match open(path, DELETE.0 | FILE_READ_ATTRIBUTES.0) {
            Ok(handle) => handle,
            Err(error)
                if error.code() == ERROR_FILE_NOT_FOUND.to_hresult()
                    || error.code() == ERROR_PATH_NOT_FOUND.to_hresult() =>
            {
                return Ok(false);
            }
            Err(error) => return Err(failed("CreateFile", error)),
        };
        let info = facts(handle.0)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
            return Ok(false);
        }
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: the handle is open with DELETE, and the information is a
        // local of the size given, alive for the call. The link goes when the
        // handle is closed, below, and nothing it points to is opened.
        unsafe {
            SetFileInformationByHandle(
                handle.0,
                FileDispositionInfo,
                (&raw const disposition).cast(),
                u32::try_from(size_of::<FILE_DISPOSITION_INFO>()).unwrap_or(0),
            )
        }
        .map_err(|error| failed("SetFileInformationByHandle", error))?;
        drop(handle);
        Ok(true)
    }

    /// See [`super::create_new_where_asked`].
    pub(super) fn create_new_where_asked(path: &Path) -> Result<std::fs::File, PlatformError> {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;

        // DELETE beside writing, so that a file that lies elsewhere can be
        // removed through this very handle; OPEN_REPARSE_POINT so that a link
        // at the name itself is never followed - CREATE_NEW refuses it anyway.
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .access_mode(FILE_GENERIC_WRITE.0 | DELETE.0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(path)
            .map_err(|source| PlatformError::Call {
                call: "CreateFileW",
                source,
            })?;
        let handle = HANDLE(file.as_raw_handle());
        let lies = final_path(handle);
        let asked = std::path::absolute(path)
            .ok()
            .and_then(|absolute| long_path(&absolute));
        if let (Some(lies), Some(asked)) = (&lies, &asked)
            && super::same_place(lies, asked)
        {
            return Ok(file);
        }
        let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
        // SAFETY: the handle is the open file's, with DELETE, held by `file`
        // for the call; the information is a local of the size given, alive
        // for the call. The file goes when `file` is dropped below. Nothing
        // has been written into it.
        let deleted = unsafe {
            SetFileInformationByHandle(
                handle,
                FileDispositionInfo,
                (&raw const disposition).cast(),
                u32::try_from(size_of::<FILE_DISPOSITION_INFO>()).unwrap_or(0),
            )
        };
        drop(file);
        tracing::warn!(
            asked = %path.display(),
            lies = lies.as_deref().unwrap_or("unknown"),
            deleted = deleted.is_ok(),
            "a new file did not lie where it was asked for"
        );
        Err(refused(
            path,
            match (lies, deleted) {
                (None, _) => "where the new file lies could not be learned - it was removed again",
                (Some(_), Ok(())) => {
                    "the new file lay elsewhere - a junction or link on the way - and was removed again"
                }
                (Some(_), Err(_)) => {
                    "the new file lay elsewhere - a junction or link on the way - and could not be removed"
                }
            },
        ))
    }

    /// Where an open file really lies, every link on the way followed, with
    /// long names and a drive letter (`FILE_NAME_NORMALIZED`,
    /// `VOLUME_NAME_DOS`).
    fn final_path(handle: HANDLE) -> Option<String> {
        let mut buffer = vec![0u16; 512];
        loop {
            // SAFETY: the caller holds the handle open for the call, and the
            // call writes no more than the length of `buffer`, which it is
            // handed as a slice.
            let length = unsafe {
                GetFinalPathNameByHandleW(
                    handle,
                    &mut buffer,
                    GETFINALPATHNAMEBYHANDLE_FLAGS(FILE_NAME_NORMALIZED.0 | VOLUME_NAME_DOS.0),
                )
            };
            let length = usize::try_from(length).ok()?;
            if length == 0 {
                return None;
            }
            // Too short: the length asked for includes the terminating null.
            if length >= buffer.len() {
                buffer.resize(length.checked_add(1)?, 0);
                continue;
            }
            return buffer.get(..length).map(String::from_utf16_lossy);
        }
    }

    /// A path with every short name in it expanded, as written - a junction
    /// on the way stays the name it has, not where it points.
    fn long_path(path: &Path) -> Option<String> {
        let name = wide(path);
        let mut buffer = vec![0u16; 512];
        loop {
            // SAFETY: `name` is a null-terminated wide string that outlives
            // the call, and the call writes no more than the length of
            // `buffer`, which it is handed as a slice.
            let length = unsafe { GetLongPathNameW(PCWSTR(name.as_ptr()), Some(&mut buffer)) };
            let length = usize::try_from(length).ok()?;
            if length == 0 {
                return None;
            }
            if length >= buffer.len() {
                buffer.resize(length.checked_add(1)?, 0);
                continue;
            }
            return buffer.get(..length).map(String::from_utf16_lossy);
        }
    }

    /// See [`super::replace_through`].
    pub(super) fn replace_through(from: &Path, to: &Path) -> Result<(), PlatformError> {
        let source = wide(from);
        let target = wide(to);
        // SAFETY: both names are null-terminated wide strings that outlive the
        // call, and the flags are constants. The call takes nothing else.
        unsafe {
            MoveFileExW(
                PCWSTR(source.as_ptr()),
                PCWSTR(target.as_ptr()),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        }
        .map_err(|error| failed("MoveFileExW", error))
    }

    fn refused(path: &Path, reason: &'static str) -> PlatformError {
        PlatformError::Refused {
            path: path.display().to_string(),
            reason,
        }
    }

    /// A security descriptor made from SDDL, freed when dropped.
    struct Descriptor(PSECURITY_DESCRIPTOR);

    impl Descriptor {
        fn from_sddl(sddl: &str) -> Result<Self, PlatformError> {
            let text: Vec<u16> = sddl.encode_utf16().chain(std::iter::once(0)).collect();
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            // SAFETY: `text` is a null-terminated wide string and `descriptor`
            // a valid place for the result, which `Drop` frees.
            unsafe {
                ConvertStringSecurityDescriptorToSecurityDescriptorW(
                    PCWSTR(text.as_ptr()),
                    SDDL_REVISION_1,
                    &raw mut descriptor,
                    None,
                )
            }
            .map_err(|error| {
                failed("ConvertStringSecurityDescriptorToSecurityDescriptor", error)
            })?;
            Ok(Self(descriptor))
        }

        /// Its access list, pointing into the descriptor.
        ///
        /// Refused where there is none. A descriptor without an access
        /// list hands back a null pointer, and `SetSecurityInfo` reads a null
        /// access list as no restriction at all - everyone may do everything.
        /// Every descriptor this module builds names one (`D:P...`), so this
        /// does not happen today; it is here so that a descriptor written
        /// differently tomorrow is refused instead of opening the folder.
        fn dacl(&self) -> Result<*mut ACL, PlatformError> {
            let mut present = windows::core::BOOL::default();
            let mut defaulted = windows::core::BOOL::default();
            let mut dacl: *mut ACL = std::ptr::null_mut();
            // SAFETY: the descriptor is valid while `self` lives, and all three
            // out-parameters are valid places to write to.
            unsafe {
                GetSecurityDescriptorDacl(
                    self.0,
                    &raw mut present,
                    &raw mut dacl,
                    &raw mut defaulted,
                )
            }
            .map_err(|error| failed("GetSecurityDescriptorDacl", error))?;
            if !present.as_bool() || dacl.is_null() {
                return Err(PlatformError::Call {
                    call: "GetSecurityDescriptorDacl",
                    source: std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "the descriptor has no access list, which would grant everyone everything",
                    ),
                });
            }
            Ok(dacl)
        }

        /// Its owner, pointing into the descriptor.
        fn owner(&self) -> Result<PSID, PlatformError> {
            let mut owner = PSID::default();
            let mut defaulted = windows::core::BOOL::default();
            // SAFETY: as above.
            unsafe { GetSecurityDescriptorOwner(self.0, &raw mut owner, &raw mut defaulted) }
                .map_err(|error| failed("GetSecurityDescriptorOwner", error))?;
            Ok(owner)
        }
    }

    impl Drop for Descriptor {
        fn drop(&mut self) {
            if !self.0.0.is_null() {
                // SAFETY: both conversions and GetSecurityInfo allocate with
                // LocalAlloc; this is the matching free, and nothing points
                // into the descriptor any more.
                let _ = unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
            }
        }
    }

    /// A handle, closed when dropped.
    struct Handle(HANDLE);

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: the handle was opened by this module and is not used
            // after this point.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// Opens a path itself - never what a junction or link points to.
    fn open(path: &Path, access: u32) -> Result<Handle, windows::core::Error> {
        let name = wide(path);
        // SAFETY: `name` is a null-terminated wide string. BACKUP_SEMANTICS
        // lets a folder be opened at all, OPEN_REPARSE_POINT opens a junction
        // or link as itself instead of following it.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(name.as_ptr()),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
                None,
            )
        }?;
        Ok(Handle(handle))
    }

    /// What the file system says about an open file or folder.
    fn facts(handle: HANDLE) -> Result<BY_HANDLE_FILE_INFORMATION, PlatformError> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the caller hands in a handle it holds open for the call,
        // and `info` is a valid place to write to.
        unsafe { GetFileInformationByHandle(handle, &raw mut info) }
            .map_err(|error| failed("GetFileInformationByHandle", error))?;
        Ok(info)
    }

    /// The security descriptor of an open object, as far as asked for.
    fn descriptor_of(
        handle: HANDLE,
        what: OBJECT_SECURITY_INFORMATION,
    ) -> Result<(Descriptor, PSID), PlatformError> {
        let mut owner = PSID::default();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the caller holds the handle open, with READ_CONTROL, for
        // the call; the owner points into the descriptor, which the returned
        // `Descriptor` frees - so both are handed back together and the owner
        // is not used beyond it.
        let result = unsafe {
            GetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                what,
                Some(&raw mut owner),
                None,
                None,
                None,
                Some(&raw mut descriptor),
            )
        };
        let descriptor = Descriptor(descriptor);
        result
            .ok()
            .map_err(|error| failed("GetSecurityInfo", error))?;
        Ok((descriptor, owner))
    }

    /// Whether a SID is SYSTEM or the administrators.
    fn is_service_or_administrators(sid: PSID) -> bool {
        // SAFETY: the SID is valid for the duration of the call; callers hold
        // the descriptor it points into. The same for the second call.
        let system = unsafe { IsWellKnownSid(sid, WinLocalSystemSid) }.as_bool();
        // SAFETY: as above.
        system || unsafe { IsWellKnownSid(sid, WinBuiltinAdministratorsSid) }.as_bool()
    }

    /// Whether a SID is the account this process runs as.
    fn is_own_account(sid: PSID) -> Result<bool, PlatformError> {
        let mut token = HANDLE::default();
        // SAFETY: returns the pseudo handle for this process, which needs no
        // closing; it takes nothing.
        let process = unsafe { GetCurrentProcess() };
        // SAFETY: `token` is a valid place for the result.
        unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }
            .map_err(|error| failed("OpenProcessToken", error))?;
        let token = Handle(token);
        let buffer = crate::token::token_information(token.0, TokenUser)?;
        // TokenUser fills the buffer with a TOKEN_USER followed by the SID it
        // points at; `view` checks that Windows wrote at least that much.
        let user = buffer.view::<TOKEN_USER>()?;
        // SAFETY: both SIDs are valid for the call: one lives in `buffer`,
        // the other in the caller's descriptor.
        Ok(unsafe { EqualSid(sid, user.User.Sid) }.is_ok())
    }

    /// A SID as text, `S-1-5-…`, for a message.
    fn sid_text(sid: PSID) -> String {
        let mut text = PWSTR::null();
        // SAFETY: the SID is valid for the call and `text` a valid place for
        // the string, which is freed below after being copied.
        if unsafe { ConvertSidToStringSidW(sid, &raw mut text) }.is_err() {
            return "another account".to_owned();
        }
        // SAFETY: on success `text` is a null-terminated wide string.
        let copied = unsafe { text.to_string() }.unwrap_or_else(|_| "another account".to_owned());
        // SAFETY: the string was allocated with LocalAlloc by the conversion
        // and is not used after this.
        let _ = unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
        copied
    }

    pub(super) fn secure(
        path: &Path,
        readers: Readers,
        own: bool,
    ) -> Result<Secured, PlatformError> {
        // The owner is part of the descriptor a new folder is created with,
        // so that there is no moment in which it belongs to anybody else.
        let wanted = Descriptor::from_sddl(&wanted_descriptor(readers, own))?;

        let attributes = SECURITY_ATTRIBUTES {
            nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).unwrap_or(0),
            lpSecurityDescriptor: wanted.0.0,
            bInheritHandle: false.into(),
        };
        let name = wide(path);
        // SAFETY: the name is a null-terminated wide string and `attributes`
        // points at a descriptor alive until after the call.
        match unsafe { CreateDirectoryW(PCWSTR(name.as_ptr()), Some(&raw const attributes)) } {
            Ok(()) => return Ok(Secured::Created),
            Err(error) if error.code() == ERROR_ALREADY_EXISTS.to_hresult() => {}
            Err(error) => return Err(failed("CreateDirectory", error)),
        }

        // It is there already. Opened as itself, so that what is judged and
        // what is changed are the same object - and at first only to read
        // its owner: another account's folder is not written to at all
        // (decided on 2026-11-14). One that
        // refuses even that is reported as another account's, so that the
        // caller moves it aside - which takes no right on the folder, only
        // the parent's leave to delete in it (ADR-0260).
        let judged = match open(path, READ_CONTROL.0) {
            Ok(judged) => judged,
            Err(error) if error.code() == ERROR_ACCESS_DENIED.to_hresult() => {
                return Ok(Secured::TakenOver);
            }
            Err(error) => return Err(failed("CreateFile", error)),
        };
        let info = facts(judged.0)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Err(refused(path, "it is a junction or a symbolic link"));
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0 {
            return Err(refused(path, "it is not a folder"));
        }

        let (current, owner) = descriptor_of(judged.0, OWNER_SECURITY_INFORMATION)?;
        let ours = is_service_or_administrators(owner);
        drop(current);
        if !ours {
            // Left as it is. An access list set here is handed down into
            // everything inside - and through a hard link that account put
            // there, onto a file anywhere on the volume, with this process's
            // rights. The caller moves the folder aside instead.
            return Ok(Secured::TakenOver);
        }

        // Ours: opened again with the rights to change it, and held to be
        // the folder just judged - not one put in its place meanwhile.
        let mut access = READ_CONTROL.0 | WRITE_DAC.0;
        if own {
            access |= WRITE_OWNER.0;
        }
        let handle = opened_again(path, &info, access)?;
        drop(judged);

        set(&handle, &wanted, own)?;
        Ok(Secured::Kept)
    }

    /// Sets the protected access list of `wanted` - and its owner, where
    /// `own` - on the folder of SYSTEM's or the administrators' that `handle`
    /// holds open with `WRITE_DAC` (and `WRITE_OWNER` where `own`).
    ///
    /// `SetSecurityInfo` hands the list's inheritable entries down to
    /// everything already inside that inherits - files, and folders with what
    /// is in them: a file made while the folder still let users read keeps no
    /// entry for them once the list no longer hands one down (ADR-0265;
    /// measured on 2026-11-16, test
    /// `a_file_already_there_takes_the_list_its_folder_is_set_to`). That is
    /// why it is never called on another account's folder.
    fn set(handle: &Handle, wanted: &Descriptor, own: bool) -> Result<(), PlatformError> {
        let mut what = DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION;
        let new_owner = if own {
            what |= OWNER_SECURITY_INFORMATION;
            Some(wanted.owner()?)
        } else {
            None
        };
        let dacl = wanted.dacl()?;
        // SAFETY: the caller holds the handle open with WRITE_DAC (and
        // WRITE_OWNER when an owner is set); the owner and the access list
        // point into `wanted`, which the caller holds for the call.
        unsafe {
            SetSecurityInfo(
                handle.0,
                SE_FILE_OBJECT,
                what,
                new_owner,
                None,
                Some(dacl.cast_const()),
                None,
            )
        }
        .ok()
        .map_err(|error| failed("SetSecurityInfo", error))
    }

    /// `path` opened again with `access`, as itself, and held to be the
    /// folder `judged` describes - by its volume and its file index. Another
    /// folder put in its place meanwhile is refused, not changed; the handle
    /// the judgement was made through is still open then, so the folder
    /// judged cannot have gone and had its index handed on.
    ///
    /// Through the path and not through the handle: `ReOpenFile` refuses a
    /// folder (measured on 2026-11-14; test
    /// `a_folder_is_not_opened_again_through_its_handle`).
    fn opened_again(
        path: &Path,
        judged: &BY_HANDLE_FILE_INFORMATION,
        access: u32,
    ) -> Result<Handle, PlatformError> {
        let handle = open(path, access).map_err(|error| failed("CreateFile", error))?;
        let found = facts(handle.0)?;
        let identity = |info: &BY_HANDLE_FILE_INFORMATION| {
            (
                info.dwVolumeSerialNumber,
                info.nFileIndexHigh,
                info.nFileIndexLow,
            )
        };
        if identity(&found) != identity(judged) {
            return Err(refused(
                path,
                "another folder was put in its place while it was judged",
            ));
        }
        Ok(handle)
    }

    /// Why the file behind an open handle may not be believed, if it may not.
    pub(super) fn owned_by_the_service(path: &Path) -> bool {
        let Ok(judged) = open(path, READ_CONTROL.0) else {
            return false;
        };
        let Ok(info) = facts(judged.0) else {
            return false;
        };
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
            || info.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0
        {
            return false;
        }
        descriptor_of(judged.0, OWNER_SECURITY_INFORMATION).is_ok_and(|(descriptor, owner)| {
            // The owner points into the descriptor, which is held until the
            // answer is had.
            let ours = is_service_or_administrators(owner);
            drop(descriptor);
            ours
        })
    }

    /// TrustedInstaller, the service that owns Windows' own files and
    /// `%ProgramFiles%` itself.
    const TRUSTED_INSTALLER: &str =
        "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

    /// The rights that let their holder change what lies at a path or put
    /// something else in its place: writing, appending (for a folder: adding
    /// files and folders), deleting it or inside it, changing its owner or
    /// its access list, and the two generic rights that include them.
    const CHANGES: u32 = GENERIC_ALL.0
        | GENERIC_WRITE.0
        | FILE_WRITE_DATA.0
        | FILE_APPEND_DATA.0
        | FILE_DELETE_CHILD.0
        | DELETE.0
        | WRITE_DAC.0
        | WRITE_OWNER.0;

    /// Whether a SID may change the program folder without that being
    /// somebody else: SYSTEM, the administrators, TrustedInstaller, and the
    /// owner's own rights (`OWNER RIGHTS`), once the owner is one of them.
    fn trusted_to_change(sid: PSID) -> bool {
        if is_service_or_administrators(sid) {
            return true;
        }
        // SAFETY: the SID is valid for the call; callers hold the
        // descriptor it points into.
        if unsafe { IsWellKnownSid(sid, WinCreatorOwnerRightsSid) }.as_bool() {
            return true;
        }
        sid_text(sid) == TRUSTED_INSTALLER
    }

    pub(super) fn changeable_by_others(path: &Path) -> Result<Option<String>, PlatformError> {
        let judged = open(path, READ_CONTROL.0).map_err(|error| failed("CreateFile", error))?;
        let info = facts(judged.0)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Ok(Some("it is a junction or a symbolic link".to_owned()));
        }
        let (descriptor, owner) = descriptor_of(
            judged.0,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
        )?;
        if !trusted_to_change(owner) {
            return Ok(Some(format!("it belongs to {}", sid_text(owner))));
        }
        let Ok(dacl) = descriptor.dacl() else {
            return Ok(Some(
                "it has no access list, which lets everyone change it".to_owned(),
            ));
        };
        // SAFETY: the list points into `descriptor`, held until the end of
        // this function.
        let count = unsafe { (*dacl).AceCount };
        for index in 0..u32::from(count) {
            let mut ace: *mut core::ffi::c_void = std::ptr::null_mut();
            // SAFETY: the list is valid while `descriptor` lives, the index
            // is below its count, and `ace` is a valid place for the pointer.
            unsafe { GetAce(dacl, index, &raw mut ace) }
                .map_err(|error| failed("GetAce", error))?;
            // SAFETY: every entry begins with its header, and GetAce handed
            // back a pointer to one inside the list, aligned as entries are.
            let header = unsafe { *ace.cast::<ACE_HEADER>() };
            if u32::from(header.AceFlags) & INHERIT_ONLY_ACE.0 != 0 {
                // Handed down to what is made inside, not this path's own.
                continue;
            }
            match u32::from(header.AceType) {
                ACCESS_ALLOWED_ACE_TYPE | ACCESS_ALLOWED_CALLBACK_ACE_TYPE => {
                    let allowed = ace.cast::<ACCESS_ALLOWED_ACE>();
                    // SAFETY: entries of these two kinds are laid out as
                    // ACCESS_ALLOWED_ACE - header, mask, then the SID from
                    // `SidStart` on -, all of it inside the list.
                    let mask = unsafe { (*allowed).Mask };
                    if mask & CHANGES == 0 {
                        continue;
                    }
                    // SAFETY: as above; the SID begins at `SidStart`.
                    let sid = PSID(unsafe { (&raw mut (*allowed).SidStart).cast() });
                    if !trusted_to_change(sid) {
                        return Ok(Some(format!("{} may change it", sid_text(sid))));
                    }
                }
                ACCESS_ALLOWED_OBJECT_ACE_TYPE | ACCESS_ALLOWED_CALLBACK_OBJECT_ACE_TYPE => {
                    return Ok(Some(
                        "its access list grants rights of a kind this does not read".to_owned(),
                    ));
                }
                // Entries that deny, and kinds that grant nothing.
                _ => {}
            }
        }
        drop(descriptor);
        Ok(None)
    }

    fn judge(handle: HANDLE) -> Result<Option<Distrust>, PlatformError> {
        let info = facts(handle)?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
            return Ok(Some(Distrust::ReparsePoint));
        }
        if info.nNumberOfLinks > 1 {
            return Ok(Some(Distrust::Linked));
        }

        let (_descriptor, owner) = descriptor_of(handle, OWNER_SECURITY_INFORMATION)?;
        if is_service_or_administrators(owner) || is_own_account(owner)? {
            Ok(None)
        } else {
            Ok(Some(Distrust::Owner(sid_text(owner))))
        }
    }

    pub(super) fn open_trusted(path: &Path) -> Result<Opened, PlatformError> {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;

        // Reading access includes READ_CONTROL, which the owner is read
        // with. Opened as itself: a link is judged, not followed.
        let file = match std::fs::OpenOptions::new()
            .read(true)
            .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
            .open(path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Opened::Missing);
            }
            Err(error) => {
                let code = error.raw_os_error().unwrap_or_default();
                return Err(failed(
                    "CreateFile",
                    windows::core::Error::from_hresult(windows::core::HRESULT::from_win32(
                        code.cast_unsigned(),
                    )),
                ));
            }
        };
        Ok(match judge(HANDLE(file.as_raw_handle()))? {
            None => Opened::Trusted(file),
            Some(why) => Opened::Untrusted(why),
        })
    }

    pub(super) fn access_of(path: &Path) -> Result<String, PlatformError> {
        let handle = open(path, READ_CONTROL.0).map_err(|error| failed("CreateFile", error))?;
        let (descriptor, _owner) = descriptor_of(handle.0, DACL_SECURITY_INFORMATION)?;
        let mut text = PWSTR::null();
        // SAFETY: the descriptor is valid and `text` a valid place for the
        // string, which is freed below after being copied.
        unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                descriptor.0,
                SDDL_REVISION_1,
                DACL_SECURITY_INFORMATION,
                &raw mut text,
                None,
            )
        }
        .map_err(|error| failed("ConvertSecurityDescriptorToStringSecurityDescriptor", error))?;
        // SAFETY: on success `text` is a null-terminated wide string.
        let copied = unsafe { text.to_string() }.unwrap_or_default();
        // SAFETY: allocated with LocalAlloc by the conversion, not used after.
        let _ = unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
        Ok(copied)
    }

    #[cfg(test)]
    mod tests {
        use super::{
            DACL_SECURITY_INFORMATION, Descriptor, PROTECTED_DACL_SECURITY_INFORMATION,
            READ_CONTROL, SE_FILE_OBJECT, SetSecurityInfo, WRITE_DAC, facts, open, opened_again,
        };

        /// ADR-0260: a folder whose access list gives this process
        /// nothing - here its own owner rights taken away with an `OW` entry
        /// that grants no more than waiting on it - is reported as another
        /// account's, and is moved and removed by the parent's leave alone,
        /// with no right on the folder itself. The service stands in the
        /// same place towards a folder whose list gives SYSTEM nothing, under
        /// `%ProgramData%`, which lets SYSTEM delete in it.
        #[test]
        fn a_folder_that_shuts_this_process_out_is_another_account_s_and_moves_by_its_parent() {
            use super::{
                CreateDirectoryW, ERROR_ACCESS_DENIED, PCWSTR, Readers, SECURITY_ATTRIBUTES,
                Secured, secure, wide,
            };

            let scratch = Scratch::new("shut");
            let folder = scratch.0.join("HardwareCockpit");
            let shut = Descriptor::from_sddl("D:P(A;;0x100000;;;OW)").expect("a descriptor");
            let attributes = SECURITY_ATTRIBUTES {
                nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).expect("a size"),
                lpSecurityDescriptor: shut.0.0,
                bInheritHandle: false.into(),
            };
            let name = wide(&folder);
            // SAFETY: the name is a null-terminated wide string and
            // `attributes` points at a descriptor alive until after the call.
            unsafe { CreateDirectoryW(PCWSTR(name.as_ptr()), Some(&raw const attributes)) }
                .expect("made shut");
            let refused = open(&folder, READ_CONTROL.0).map(|_| ());
            assert_eq!(
                refused.map_err(|error| error.code()),
                Err(ERROR_ACCESS_DENIED.to_hresult()),
                "not even its owner may read it"
            );

            assert_eq!(
                secure(&folder, Readers::Users, false).expect("judged"),
                Secured::TakenOver
            );

            let aside = scratch.0.join("HardwareCockpit.untrusted");
            std::fs::rename(&folder, &aside).expect("moved by the parent's leave");
            assert!(!folder.exists());
            std::fs::remove_dir(&aside).expect("removed by the parent's leave");
        }

        /// A descriptor without an access list is refused, not handed on as
        /// a null pointer that would grant everyone everything.
        #[test]
        fn a_descriptor_without_an_access_list_is_refused() {
            let owner_only = Descriptor::from_sddl("O:BA").expect("a descriptor");
            assert!(owner_only.dacl().is_err());

            let protected = Descriptor::from_sddl("O:BAD:P(A;;FA;;;SY)").expect("a descriptor");
            assert!(protected.dacl().is_ok());
        }

        /// ADR-0265: a file made while its folder still let
        /// users read - `config.json` in the data directory of an earlier
        /// build, a copy in its `backups` - keeps no entry for them once the
        /// folder is set again the way a folder of the service's own is at
        /// every start: judged, opened again and `set`. Measured on
        /// 2026-11-16: `SetSecurityInfo` hands the new list down onto what is
        /// already inside. A test cannot reach `secure`'s own way there - the
        /// folder belongs to the test's account, which `secure` takes for
        /// another account's - so it takes the same steps after the judging.
        #[test]
        fn a_file_already_there_takes_the_list_its_folder_is_set_to() {
            use super::{
                CreateDirectoryW, PCWSTR, Readers, SECURITY_ATTRIBUTES, set, wanted_descriptor,
                wide,
            };

            for (name, readers) in [
                ("HardwareCockpit", Readers::Listing),
                ("backups", Readers::Nobody),
            ] {
                let scratch = Scratch::new("set-again");
                let folder = scratch.0.join(name);
                // As an earlier build made both: users may read, handed down.
                let earlier = Descriptor::from_sddl(&wanted_descriptor(Readers::Users, false))
                    .expect("a descriptor");
                let attributes = SECURITY_ATTRIBUTES {
                    nLength: u32::try_from(size_of::<SECURITY_ATTRIBUTES>()).expect("a size"),
                    lpSecurityDescriptor: earlier.0.0,
                    bInheritHandle: false.into(),
                };
                let path = wide(&folder);
                // SAFETY: the name is a null-terminated wide string and
                // `attributes` points at a descriptor alive until after the
                // call.
                unsafe { CreateDirectoryW(PCWSTR(path.as_ptr()), Some(&raw const attributes)) }
                    .expect("made as an earlier build made it");
                let file = folder.join("config.json");
                std::fs::write(&file, b"{}").expect("written");
                let before = super::access_of(&file).expect("readable");
                assert!(before.contains(";;;BU)"), "{name}: handed down: {before}");

                let judged = open(&folder, READ_CONTROL.0).expect("opened to read");
                let info = facts(judged.0).expect("facts");
                let handle = opened_again(&folder, &info, READ_CONTROL.0 | WRITE_DAC.0)
                    .expect("the folder judged");
                drop(judged);
                let wanted = Descriptor::from_sddl(&wanted_descriptor(readers, false))
                    .expect("a descriptor");
                set(&handle, &wanted, false).expect("set");
                drop(handle);

                let after = super::access_of(&file).expect("readable");
                assert!(!after.contains(";;;BU)"), "{name}: {after}");
                assert!(
                    after.contains(";;;SY)") && after.contains(";;;BA)"),
                    "{name}: {after}"
                );
                assert_eq!(
                    std::fs::read(&file).expect("still the test's to read"),
                    b"{}",
                    "{name}"
                );
            }
        }

        /// A folder of its own under the temporary one, removed afterwards.
        struct Scratch(std::path::PathBuf);

        impl Scratch {
            fn new(what: &str) -> Self {
                static COUNTER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
                let path = std::env::temp_dir().join(format!(
                    "hwcockpit-folder-imp-{what}-{}-{}",
                    std::process::id(),
                    COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                ));
                std::fs::create_dir_all(&path).expect("scratch folder");
                Self(path)
            }
        }

        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        /// A folder is judged through a handle that may only read, and
        /// changed through one opened again with the rights to - which is
        /// held to be the folder judged: one put in its place meanwhile is
        /// refused, and the one judged may be changed through it.
        #[test]
        fn a_folder_opened_again_is_the_one_judged_and_never_one_put_in_its_place() {
            let scratch = Scratch::new("again");
            let path = scratch.0.join("state");
            let moved = scratch.0.join("state.moved");
            std::fs::create_dir(&path).expect("made");

            // Nothing in between: the same folder, and a handle that may
            // change it.
            let judged = open(&path, READ_CONTROL.0).expect("opened to read");
            let info = facts(judged.0).expect("facts");
            let writable = opened_again(&path, &info, READ_CONTROL.0 | WRITE_DAC.0)
                .expect("the folder judged");
            let wanted =
                Descriptor::from_sddl("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;OW)").expect("a descriptor");
            // SAFETY: the handle is open with WRITE_DAC; the access list
            // points into `wanted`, alive until the end of the test.
            unsafe {
                SetSecurityInfo(
                    writable.0,
                    SE_FILE_OBJECT,
                    DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
                    None,
                    None,
                    Some(wanted.dacl().expect("an access list").cast_const()),
                    None,
                )
            }
            .ok()
            .expect("set");
            drop(writable);
            assert!(
                super::access_of(&path)
                    .expect("readable")
                    .starts_with("D:P"),
                "changed through the handle opened again"
            );

            // The path names another folder by the time it is opened again.
            std::fs::rename(&path, &moved).expect("moved");
            std::fs::create_dir(&path).expect("made in its place");
            let refused = opened_again(&path, &info, READ_CONTROL.0 | WRITE_DAC.0).err();
            assert!(
                matches!(refused, Some(crate::PlatformError::Refused { .. })),
                "{refused:?}"
            );
            drop(judged);
        }

        /// Why a folder is opened again through its path and held to its
        /// index rather than through the handle it was judged by:
        /// `ReOpenFile` refuses a folder (measured on 2026-11-14, whatever the
        /// first handle was opened with). A Windows that came to allow it
        /// fails this, and `opened_again` could then do without the path.
        #[test]
        fn a_folder_is_not_opened_again_through_its_handle() {
            use windows::Win32::Storage::FileSystem::{
                FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
                ReOpenFile,
            };

            let scratch = Scratch::new("reopen");
            let judged = open(&scratch.0, READ_CONTROL.0).expect("opened to read");
            // SAFETY: the handle is open for the call; a handle the call
            // hands back is closed as it is dropped below.
            let again = unsafe {
                ReOpenFile(
                    judged.0,
                    READ_CONTROL.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    FILE_FLAG_BACKUP_SEMANTICS,
                )
            };
            let refused = again.is_err();
            drop(again.map(super::Handle));
            assert!(refused, "ReOpenFile opened a folder again");
        }
    }
}

// The folders being secured are Windows folders; elsewhere there is nothing
// to test.
#[cfg(test)]
#[cfg(windows)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A folder of its own under the temporary one, removed afterwards.
    struct Scratch(PathBuf);

    impl Scratch {
        /// Numbered, not timed: the clock moves in steps of 100 ns on
        /// Windows, and two tests starting in the same step would share a
        /// folder - and find each other's `logs` in it.
        fn new() -> Self {
            static COUNTER: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "hwcockpit-folder-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).expect("scratch folder");
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Protected, and users may read and nothing else - the whole point.
    fn assert_protected_and_read_only(path: &Path) {
        let sddl = access_of(path).expect("the rights can be read");
        assert!(sddl.starts_with("D:P"), "{sddl}");
        for entry in sddl.split('(').skip(1) {
            if entry.contains(";;;BU)") {
                assert!(entry.contains("0x1200a9"), "users may only read: {sddl}");
            }
        }
    }

    /// The swap that waits for the disk still swaps the way it did.
    ///
    /// What this change is for - surviving a power cut - cannot be tested from
    /// here; nobody pulls a plug in `cargo test`. What can be tested is the
    /// risk it carries: `MoveFileExW` replaced `std::fs::rename`, and a
    /// difference in *that* behaviour would lose a configuration on an
    /// ordinary Tuesday rather than on a rare one.
    #[test]
    fn replacing_through_puts_the_new_file_in_the_old_one_s_place() {
        let scratch = Scratch::new();
        let target = scratch.0.join("config.json");
        let temporary = scratch.0.join("config.json.new");

        // Over a name that is not there yet - the very first save.
        std::fs::write(&temporary, b"first").expect("written");
        replace_through(&temporary, &target).expect("replaced");
        assert_eq!(std::fs::read(&target).expect("read"), b"first");
        assert!(!temporary.exists(), "the temporary name is gone");

        // And over one that is: the old content must not survive in any form.
        std::fs::write(&temporary, b"second").expect("written");
        replace_through(&temporary, &target).expect("replaced");
        assert_eq!(std::fs::read(&target).expect("read"), b"second");
        assert!(!temporary.exists());
    }

    /// A source that is not there fails rather than emptying the target.
    #[test]
    fn replacing_through_with_nothing_to_move_leaves_the_target_alone() {
        let scratch = Scratch::new();
        let target = scratch.0.join("config.json");
        std::fs::write(&target, b"the one that counts").expect("written");

        assert!(replace_through(&scratch.0.join("absent.new"), &target).is_err());
        assert_eq!(
            std::fs::read(&target).expect("read"),
            b"the one that counts",
            "a failed swap must not take the file with it"
        );
    }

    #[test]
    fn a_new_folder_is_created_protected() {
        let scratch = Scratch::new();
        let folder = scratch.0.join("logs");
        assert_eq!(
            secure_directory_for_tests(&folder, Readers::Users).expect("secured"),
            Secured::Created
        );
        assert_protected_and_read_only(&folder);
    }

    /// A folder somebody else made is said to be somebody else's and left
    /// exactly as it was: its access list is not set, because it would be
    /// handed down into whatever they put inside.
    #[test]
    fn an_existing_folder_of_another_account_is_reported_and_left_as_it_was() {
        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if crate::is_elevated().unwrap_or(false) {
            return;
        }
        let scratch = Scratch::new();
        let folder = scratch.0.join("backups");
        std::fs::create_dir(&folder).expect("made the ordinary way");
        std::fs::write(folder.join("planted"), b"somebody else's").expect("planted");
        let before = access_of(&folder).expect("readable");
        let inside = access_of(&folder.join("planted")).expect("readable");
        assert!(
            !before.starts_with("D:P"),
            "inherits from the parent: {before}"
        );

        assert_eq!(
            secure_directory_for_tests(&folder, Readers::Users).expect("judged"),
            Secured::TakenOver,
            "this test runs as an ordinary account, which is somebody else"
        );
        assert_eq!(access_of(&folder).expect("readable"), before, "not set");
        assert_eq!(
            access_of(&folder.join("planted")).expect("readable"),
            inside,
            "and nothing handed down into it"
        );
    }

    /// ADR-0260: a folder is the service's where SYSTEM or the
    /// administrators own it - `%ProgramData%` itself does -, and not where
    /// an ordinary account made it, where it is a junction, or where there
    /// is none.
    #[test]
    fn a_folder_is_the_service_s_only_where_system_or_the_administrators_own_it() {
        let program_data = crate::data_dir()
            .expect("the data directory")
            .parent()
            .expect("its parent")
            .to_path_buf();
        assert!(
            owned_by_the_service(&program_data),
            "{}",
            program_data.display()
        );

        let scratch = Scratch::new();
        let made = scratch.0.join("HardwareCockpit");
        std::fs::create_dir(&made).expect("made the ordinary way");
        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if !crate::is_elevated().unwrap_or(false) {
            assert!(
                !owned_by_the_service(&made),
                "this test runs as an ordinary account, which is somebody else"
            );
        }

        // Judged as the link it is, never as what it points to - which is
        // why a folder of the scratch's own will do as the target.
        let junction = scratch.0.join("state");
        let linked = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&made)
            .output()
            .expect("cmd runs");
        assert!(linked.status.success(), "{linked:?}");
        assert!(
            !owned_by_the_service(&junction),
            "a junction is not a folder"
        );
        assert!(!owned_by_the_service(&scratch.0.join("missing")));
    }

    /// ADR-0040: `%ProgramFiles%` and a file of Windows' own may be changed
    /// by nobody but SYSTEM, the administrators and TrustedInstaller; a
    /// folder an ordinary account made is that account's, and a junction is
    /// said as one, whatever it points to.
    #[test]
    fn only_a_folder_nobody_else_may_change_is_one_to_register_from() {
        let program_files = crate::registration::program_files().expect("the known folder");
        assert_eq!(
            changeable_by_others(&program_files).expect("judged"),
            None,
            "{}",
            program_files.display()
        );
        let system = PathBuf::from(std::env::var_os("SystemRoot").expect("Windows"))
            .join("System32")
            .join("kernel32.dll");
        assert_eq!(changeable_by_others(&system).expect("judged"), None);

        let scratch = Scratch::new();
        let made = scratch.0.join("HardwareCockpit");
        std::fs::create_dir(&made).expect("made the ordinary way");
        let said = changeable_by_others(&made).expect("judged");
        // Elevated, what this test makes belongs to the administrators, and
        // there is no other account here to make it.
        if !crate::is_elevated().unwrap_or(false) {
            assert!(
                said.as_deref()
                    .is_some_and(|said| said.starts_with("it belongs to S-1-5-")),
                "{said:?}"
            );
        }

        let junction = scratch.0.join("linked");
        let linked = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&program_files)
            .output()
            .expect("cmd runs");
        assert!(linked.status.success(), "{linked:?}");
        assert_eq!(
            changeable_by_others(&junction).expect("judged").as_deref(),
            Some("it is a junction or a symbolic link")
        );
        std::fs::remove_dir(&junction).expect("the link removed");
    }

    /// The saved hardware state is nobody's to read but the service's.
    ///
    /// Checked on the list rather than on a folder: a folder protected like
    /// this is one an ordinary test account can neither read nor remove.
    #[test]
    fn the_state_is_for_the_service_and_the_administrators_only() {
        let nobody = access_list(Readers::Nobody);
        assert!(nobody.starts_with("D:P"), "{nobody}");
        assert!(!nobody.contains(";;;BU)"), "{nobody}");
        assert!(
            nobody.contains(";;;SY)") && nobody.contains(";;;BA)"),
            "{nobody}"
        );
    }

    /// ADR-0265: every user may open the data directory and
    /// list it - their entry applies to the folder alone, handed down to
    /// nothing inside -, and SYSTEM and the administrators keep full access,
    /// handed down. Checked on the list, as the state's is; a folder made
    /// with it is the next test's.
    #[test]
    fn the_data_directory_lets_users_list_it_and_hands_them_nothing_down() {
        let listing = access_list(Readers::Listing);
        assert!(listing.starts_with("D:P"), "{listing}");
        assert!(
            listing.contains("(A;OICI;FA;;;SY)") && listing.contains("(A;OICI;FA;;;BA)"),
            "{listing}"
        );
        let users: Vec<&str> = listing
            .split('(')
            .filter(|entry| entry.ends_with(";;;BU)"))
            .collect();
        assert_eq!(users, ["A;;0x1200a9;;;BU)"], "{listing}");
    }

    /// ADR-0265: a file made in a data directory secured that
    /// way - `config.json`, `config.v<N>.json` - and a folder made in it the
    /// ordinary way carry no entry for the users; the data directory itself
    /// carries theirs, for itself alone.
    #[test]
    fn what_is_made_in_the_data_directory_is_not_the_users_to_read() {
        let scratch = Scratch::new();
        let root = scratch.0.join("HardwareCockpit");
        assert_eq!(
            secure_directory_for_tests(&root, Readers::Listing).expect("secured"),
            Secured::Created
        );
        let own = access_of(&root).expect("readable");
        assert!(own.starts_with("D:P"), "{own}");
        assert!(own.contains("(A;;0x1200a9;;;BU)"), "{own}");

        for name in ["config.json", "config.v1.json"] {
            std::fs::write(root.join(name), b"{}").expect("written");
            let file = access_of(&root.join(name)).expect("readable");
            assert!(!file.contains(";;;BU)"), "{name}: {file}");
            assert!(
                file.contains(";;;SY)") && file.contains(";;;BA)"),
                "{name}: {file}"
            );
        }
        std::fs::create_dir(root.join("made")).expect("made the ordinary way");
        let made = access_of(&root.join("made")).expect("readable");
        assert!(!made.contains(";;;BU)"), "{made}");
    }

    /// A junction is refused, and what it points to is left as it was.
    #[test]
    fn a_junction_is_refused_and_its_target_left_alone() {
        let scratch = Scratch::new();
        let target = scratch.0.join("elsewhere");
        let junction = scratch.0.join("logs");
        std::fs::create_dir(&target).expect("target");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&target)
            .output()
            .expect("cmd runs");
        assert!(made.status.success(), "{made:?}");
        let before = access_of(&target).expect("readable");

        let refused = secure_directory_for_tests(&junction, Readers::Users);
        assert!(
            matches!(refused, Err(PlatformError::Refused { .. })),
            "{refused:?}"
        );
        assert_eq!(access_of(&target).expect("readable"), before);
    }

    /// A new file in a folder of its own is created and handed back
    /// for writing; one at a name that is taken is not.
    #[test]
    fn a_new_file_where_it_was_asked_for_is_handed_back() {
        use std::io::Write;

        let scratch = Scratch::new();
        let path = scratch.0.join("detailed-0123456789abcdef.txt");

        let mut file = create_new_where_asked(&path).expect("created");
        file.write_all(b"the report").expect("written");
        drop(file);
        assert_eq!(std::fs::read(&path).expect("there"), b"the report");

        assert!(
            matches!(
                create_new_where_asked(&path),
                Err(PlatformError::Call { .. })
            ),
            "a name that is taken is not written over"
        );
        // A path with a step back in it names the same place.
        let roundabout = scratch.0.join("..").join(
            scratch
                .0
                .file_name()
                .expect("a name")
                .to_string_lossy()
                .as_ref(),
        );
        assert!(create_new_where_asked(&roundabout.join("second.txt")).is_ok());

        // And so does one in short names, as `%TEMP%` often is: the scratch
        // folder's name is longer than eight characters. Where the volume
        // makes no short names the spelling is the long one, and this proves
        // less.
        let short = short_path(&scratch.0);
        assert!(create_new_where_asked(&short.join("third.txt")).is_ok());
        assert!(scratch.0.join("third.txt").is_file());
    }

    /// The short spelling of an existing path, as Windows gives it.
    fn short_path(path: &Path) -> PathBuf {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        use windows::Win32::Storage::FileSystem::GetShortPathNameW;
        use windows::core::PCWSTR;

        let name: Vec<u16> = path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut buffer = vec![0u16; 1024];
        // SAFETY: `name` is null-terminated and outlives the call, which
        // writes no more than the length of `buffer`, handed as a slice.
        let length = unsafe { GetShortPathNameW(PCWSTR(name.as_ptr()), Some(&mut buffer)) };
        let length = usize::try_from(length).expect("a length");
        assert!(length > 0 && length < buffer.len(), "a short name");
        buffer.truncate(length);
        PathBuf::from(std::ffi::OsString::from_wide(&buffer))
    }

    /// A junction put in place of the folder - as another account can
    /// in its own temporary folder - has the file land elsewhere; it is found
    /// to, removed again through its handle, and the call fails. What the
    /// junction points to is left as it was.
    #[test]
    fn a_new_file_behind_a_junction_is_removed_and_refused() {
        let scratch = Scratch::new();
        let target = scratch.0.join("elsewhere");
        let junction = scratch.0.join("HardwareCockpit");
        std::fs::create_dir(&target).expect("target");
        std::fs::write(target.join("precious"), b"somebody else's").expect("written");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&target)
            .output()
            .expect("cmd runs");
        assert!(made.status.success(), "{made:?}");

        let refused = create_new_where_asked(&junction.join("detailed-0123456789abcdef.txt"));

        assert!(
            matches!(refused, Err(PlatformError::Refused { .. })),
            "{refused:?}"
        );
        let left: Vec<_> = std::fs::read_dir(&target)
            .expect("readable")
            .filter_map(|entry| entry.ok().map(|entry| entry.file_name()))
            .collect();
        assert_eq!(
            left,
            vec![std::ffi::OsString::from("precious")],
            "nothing left behind"
        );
        assert_eq!(
            std::fs::read(target.join("precious")).expect("still there"),
            b"somebody else's"
        );
    }

    /// The comparison sets aside what only says how a path is parsed, and
    /// case, and nothing else.
    #[test]
    fn two_spellings_of_one_place_are_the_same_place() {
        assert!(same_place(
            r"\\?\C:\Users\Someone\AppData\Local\Temp\HardwareCockpit\a.txt",
            r"C:\Users\someone\appdata\local\temp\HardwareCockpit\a.txt"
        ));
        assert!(same_place(
            r"\\?\UNC\server\share\a.txt",
            r"\\server\share\a.txt"
        ));
        assert!(same_place(r"C:\Temp\Ä.txt", r"c:\temp\ä.txt"));
        assert!(!same_place(
            r"\\?\C:\Elsewhere\a.txt",
            r"C:\Users\Someone\a.txt"
        ));
        assert!(!same_place(r"C:\Temp\a.txt", r"D:\Temp\a.txt"));
    }

    /// ADR-0221: a junction is removed as the link it is, and what it points
    /// to - with what is in it - stays. A folder and a missing name are left
    /// alone.
    #[test]
    fn a_junction_is_removed_as_a_link_and_what_it_points_to_stays() {
        let scratch = Scratch::new();
        let target = scratch.0.join("elsewhere");
        let junction = scratch.0.join("HardwareCockpit");
        std::fs::create_dir(&target).expect("target");
        std::fs::write(target.join("precious"), b"somebody else's").expect("written");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&target)
            .output()
            .expect("cmd runs");
        assert!(made.status.success(), "{made:?}");

        assert!(remove_link(&junction).expect("removed"));
        assert!(!junction.exists(), "the link is gone");
        assert_eq!(
            std::fs::read(target.join("precious")).expect("still there"),
            b"somebody else's"
        );

        assert!(
            !remove_link(&target).expect("judged"),
            "a folder is no link"
        );
        assert!(target.is_dir());
        assert!(!remove_link(&junction).expect("judged"), "nothing is there");
    }

    /// Trusted, and read through the handle it was judged by.
    #[test]
    fn an_ordinary_file_of_this_account_is_trusted_and_a_missing_one_missing() {
        use std::io::Read;

        let scratch = Scratch::new();
        let file = scratch.0.join("config.json");
        std::fs::write(&file, b"{\"curves\": []}").expect("written");
        let Opened::Trusted(mut opened) = open_trusted(&file).expect("judged") else {
            panic!("an ordinary file of this account is trusted");
        };
        let mut text = String::new();
        opened.read_to_string(&mut text).expect("readable");
        assert_eq!(text, "{\"curves\": []}");
        assert!(matches!(
            open_trusted(&scratch.0.join("absent.json")).expect("judged"),
            Opened::Missing
        ));
    }

    /// The file handed back stays the file that was opened and judged: one
    /// swapped in at the path afterwards is not what is read from it.
    ///
    /// What this cannot show is the moment inside `open_trusted` itself. That
    /// one is closed by there being a single open, which judging and reading
    /// share - not by anything a test could time.
    #[test]
    fn what_is_read_is_what_was_judged() {
        use std::io::Read;

        let scratch = Scratch::new();
        let file = scratch.0.join("config.json");
        std::fs::write(&file, b"judged").expect("written");
        let Opened::Trusted(mut opened) = open_trusted(&file).expect("judged") else {
            panic!("trusted");
        };
        // Moved away and replaced while open - the share mode allows both.
        std::fs::rename(&file, scratch.0.join("moved.json")).expect("moved");
        std::fs::write(&file, b"swapped").expect("replaced");

        let mut text = String::new();
        opened.read_to_string(&mut text).expect("readable");
        assert_eq!(text, "judged");
    }

    /// A hard link carries the owner of what it points at, so its owner
    /// proves nothing about who made it.
    #[test]
    fn a_hard_link_is_not_believed() {
        let scratch = Scratch::new();
        let original = scratch.0.join("original");
        let link = scratch.0.join("config.json");
        std::fs::write(&original, b"{}").expect("written");
        std::fs::hard_link(&original, &link).expect("linked");
        assert!(matches!(
            open_trusted(&link).expect("judged"),
            Opened::Untrusted(Distrust::Linked)
        ));
    }
}
