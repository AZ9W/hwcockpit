// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Binding to PawnIOLib, the user mode library of the PawnIO kernel driver
//! (ADR-0004).
//!
//! PawnIO runs signed Pawn modules inside the kernel and exposes them through
//! named functions. This module never talks to the device directly the way
//! LibreHardwareMonitor does: the device path is an implementation detail that
//! has already changed once, while the library is the stable interface.
//!
//! The library is **not** shipped by HardwareCockpit. It arrives with the PawnIO
//! installation that HardwareCockpit's own installer runs (ADR-0013) and is loaded
//! dynamically at runtime, never linked statically - that is what its LGPL-2.1
//! licence requires and what AGENTS.md rule 8 demands. A missing library is not
//! an error that stops HardwareCockpit; it degrades to read-only mode (F-046).
//!
//! The authoritative interface description is `PawnIOLib.h`, which ships with
//! the installation. Everything here is a safe wrapper around it; the whole
//! module is one of the two places where `unsafe` is allowed.
//!
//! The library is loaded only where Windows confirms its Authenticode signature
//! and it is signed by PawnIO's publisher ([`PAWNIO_PUBLISHER`], ADR-0234) - held
//! to the certificate's issuer and key as well as its subject, and to a lowest
//! file version, that of the PawnIO setup HardwareCockpit carries (ADR-0266):
//! [`HwError::LibraryUntrusted`] otherwise, which the service treats as no driver
//! at all and says by what helps ([`Refusal`], ADR-0269) - `driver_untrusted`,
//! `driver_certificate_new` or `driver_library_outdated` -, the reason naming each
//! of the four that did not match ([`Mismatch`]). A library that matches but whose
//! revocation Windows could not check is loaded, and [`Library::trust`] says so
//! (ADR-0238). Nor is a library used whose interface is of another major than
//! [`INTERFACE_MAJOR`]: [`HwError::InterfaceUnsupported`], freed again before any
//! entry point but its version is touched, and said as `driver_too_new`.

mod signature;

use std::path::PathBuf;

use crate::HwError;

pub use signature::{FileVersion, Mismatch, PAWNIO_PUBLISHER, Refusal, Subject, Trust, Untrusted};

/// Registry key written by the PawnIO installer.
const UNINSTALL_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO";

/// The major version of PawnIOLib's interface this build speaks (decided on
/// 2026-11-14).
///
/// The entry points this crate calls, and the signatures it calls them with
/// (`imp::Fn*`), are those of interface 2, as `PawnIOLib.h` of PawnIO 2.2.0
/// declares them - a package whose library reports itself as 2.0.0
/// ([`Version`]). A library that reports another major is not used at all
/// ([`Library::load`], [`crate::HwError::InterfaceUnsupported`]): a new major
/// may change what an entry point takes, and a call with the old signature
/// would hand the library - and through it the driver - arguments it does not
/// expect, in the one process that writes to hardware. Any minor and patch of
/// major 2 is used. The service says a newer major as `driver_too_new`.
pub const INTERFACE_MAJOR: u16 = 2;

/// Version of PawnIO, as reported by `pawnio_version`.
///
/// **This is the interface version of the library, not the version of the
/// installed package.** On a machine with PawnIO 2.2.0.0 installed, the library
/// reports 2.0.0. It decides whether the library is used at all
/// ([`Version::is_spoken`]); for the minimum package version required by
/// [`crate::driver_status`] read `DisplayVersion` from the registry instead
/// (ADR-0013).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    /// Major version.
    pub major: u16,
    /// Minor version.
    pub minor: u8,
    /// Patch level.
    pub patch: u8,
}

impl Version {
    /// Decodes the packed value `(major << 16) | (minor << 8) | patch`.
    fn from_raw(raw: u32) -> Self {
        Self {
            major: (raw >> 16) as u16,
            minor: ((raw >> 8) & 0xFF) as u8,
            patch: (raw & 0xFF) as u8,
        }
    }

    /// Whether this build speaks the interface: its major is
    /// [`INTERFACE_MAJOR`], whatever its minor and patch.
    pub fn is_spoken(self) -> bool {
        self.major == INTERFACE_MAJOR
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// The SHA-256 of a blob, as lower case hex.
///
/// Separate from [`verify_blob`] because a digest is worth reporting even when
/// there is nothing to compare it against: a module the administrator put
/// beside the program has no pinned value, and the only way that replacement is
/// not silent is to say which bytes were loaded.
pub fn digest_of(blob: &[u8]) -> String {
    use sha2::{Digest, Sha256};

    Sha256::digest(blob)
        .iter()
        .fold(String::with_capacity(64), |mut acc, byte| {
            use std::fmt::Write as _;
            let _ = write!(acc, "{byte:02x}");
            acc
        })
}

/// Verifies a module blob against its expected SHA-256 digest.
///
/// Module blobs are embedded in HardwareCockpit's binary and executed inside the kernel, so
/// they are checked before every load (AGENTS.md, rule 4). The digest is
/// written as lower case hex.
///
/// # Errors
///
/// [`HwError::BlobMismatch`] when the blob's digest is not the expected one.
pub fn verify_blob(blob: &[u8], expected_sha256: &str) -> Result<(), HwError> {
    let actual = digest_of(blob);
    if actual == expected_sha256.to_ascii_lowercase() {
        Ok(())
    } else {
        Err(HwError::BlobMismatch {
            expected: expected_sha256.to_ascii_lowercase(),
            actual,
        })
    }
}

#[cfg(windows)]
mod imp {
    use super::{PathBuf, UNINSTALL_KEY, Version};
    use crate::HwError;
    use windows::Win32::Foundation::{ERROR_SUCCESS, FreeLibrary, HANDLE, HMODULE};
    use windows::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        LoadLibraryExW,
    };
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::{HRESULT, PCSTR, PCWSTR, s};

    type FnVersion = unsafe extern "system" fn(*mut u32) -> HRESULT;
    type FnOpen = unsafe extern "system" fn(*mut HANDLE) -> HRESULT;
    type FnLoad = unsafe extern "system" fn(HANDLE, *const u8, usize) -> HRESULT;
    type FnExecute = unsafe extern "system" fn(
        HANDLE,
        PCSTR,
        *const u64,
        usize,
        *mut u64,
        usize,
        *mut usize,
    ) -> HRESULT;
    type FnClose = unsafe extern "system" fn(HANDLE) -> HRESULT;

    /// Turns a Rust string into a null terminated UTF-16 buffer.
    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Reads a string value from `HKEY_LOCAL_MACHINE`.
    pub(crate) fn registry_string(subkey: &str, value: &str) -> Option<String> {
        let subkey = wide(subkey);
        let value = wide(value);
        let mut bytes: u32 = 0;

        // SAFETY: both name pointers are null terminated and stay alive for the
        // call. Passing no data buffer asks the API for the required size only,
        // which it writes into `bytes`.
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&raw mut bytes),
            )
        };
        if rc != ERROR_SUCCESS || bytes == 0 {
            return None;
        }

        let mut buffer = vec![0u16; bytes as usize / 2 + 1];
        let mut bytes_again = bytes;
        // SAFETY: `buffer` holds at least `bytes` bytes, which is the size the
        // call above reported, and `bytes_again` tells the API that capacity.
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(subkey.as_ptr()),
                PCWSTR(value.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&raw mut bytes_again),
            )
        };
        if rc != ERROR_SUCCESS {
            return None;
        }

        let text = buffer.split(|&c| c == 0).next().unwrap_or_default();
        Some(String::from_utf16_lossy(text))
    }

    /// Directory PawnIO was installed into.
    ///
    /// Read from the registry as the integration guide describes, with the
    /// default location as fallback.
    pub fn install_location() -> Option<PathBuf> {
        if let Some(path) = registry_string(UNINSTALL_KEY, "InstallLocation") {
            let path = PathBuf::from(path.trim_end_matches(['\\', '/']));
            if path.is_dir() {
                return Some(path);
            }
        }
        let fallback = program_files()?.join("PawnIO");
        fallback.is_dir().then_some(fallback)
    }

    /// The programs folder, as Windows keeps it - not as the environment
    /// says.
    ///
    /// `%ProgramFiles%` is whatever the process inherited: an elevated run
    /// outside the service takes its caller's environment, and a caller can
    /// point it anywhere. The known folder is the machine's. The same call
    /// as `known_folder` in `crates/hwcockpit-platform/src/lib.rs`, made here
    /// because this crate does not depend on that one.
    pub(super) fn program_files() -> Option<PathBuf> {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{
            FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, SHGetKnownFolderPath,
        };

        // SAFETY: `FOLDERID_ProgramFiles` is a constant GUID that outlives the
        // call; no token means this account's view, which for the programs
        // folder is the machine's.
        let path =
            unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, KF_FLAG_DEFAULT, None) }.ok()?;
        // SAFETY: on success the call hands over a null-terminated wide string.
        let text = unsafe { path.to_string() };
        // SAFETY: the string was allocated by the call for the caller to free,
        // and is freed once, after it was copied.
        unsafe { CoTaskMemFree(Some(path.0 as *const core::ffi::c_void)) };
        text.ok().map(PathBuf::from)
    }

    /// Version string the installer recorded in the registry.
    ///
    /// Cheaper than loading the library and enough to decide whether the
    /// installed driver meets HardwareCockpit's minimum version (ADR-0013).
    pub fn installed_version() -> Option<String> {
        registry_string(UNINSTALL_KEY, "DisplayVersion")
    }

    /// The loaded `PawnIOLib.dll` with its resolved entry points.
    #[derive(Debug)]
    pub struct Library {
        module: HMODULE,
        version: FnVersion,
        open: FnOpen,
        load: FnLoad,
        execute: FnExecute,
        close: FnClose,
        /// How far Windows confirmed its signature (ADR-0238).
        trust: super::Trust,
    }

    // SAFETY: the module handle and the function pointers are plain values,
    // not bound to the thread that loaded the module, and valid for as long
    // as it stays loaded, which is as long as this lives.
    unsafe impl Send for Library {}
    // SAFETY: every method takes `&self` and changes nothing of it, and what it
    // calls keeps no state between calls that two threads could share:
    // PawnIOLib holds no mutable global, cache or lock, and each export works
    // on its arguments, the handle it is given and buffers of its own (PawnIO
    // 2.2.0 - the least this build accepts, `MINIMUM_PAWNIO` -
    // `PawnIOLib/PawnIOLib.cpp`, read on 2026-10-25). Two threads calling it at
    // once with handles of their own are two independent calls to the driver.
    unsafe impl Sync for Library {}

    macro_rules! resolve {
        ($module:expr, $name:literal, $ty:ty) => {{
            // SAFETY: `$module` is a module handle from LoadLibraryExW that is
            // still loaded. The name is a null terminated literal.
            let address = unsafe { GetProcAddress($module, s!($name)) };
            match address {
                // SAFETY: PawnIOLib exports this symbol with exactly the
                // signature declared above (`Fn*`), as `PawnIOLib.h` and
                // `PawnIOLib.cpp` of interface 2 declare its `PAWNIOAPI`
                // exports (PawnIO 2.2.0, which reports interface 2.0.0) - an
                // HRESULT and the arguments in that order. `load` resolves
                // `pawnio_version` first and every other export only once that
                // has reported major 2 ([`super::INTERFACE_MAJOR`]); the
                // signature of `pawnio_version` itself is the one thing taken
                // from a library of any interface, since it is how the
                // interface is learnt. The transmute only changes the call
                // signature.
                Some(ptr) => unsafe {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(ptr)
                },
                None => return Err(HwError::SymbolMissing($name)),
            }
        }};
    }

    impl Library {
        /// The library, loaded once for the process and kept.
        ///
        /// What every part of the service that talks to the driver for as long
        /// as it runs uses - the mainboard, the processor, the graphics - and
        /// what a report built in the running service uses too. Each of them
        /// used to load its own copy and leak it to get a `'static`, and the
        /// report did so on every request. LibreHardwareMonitor settles PawnIO
        /// once per process in a static constructor (`PawnIo.cs:23-42`).
        ///
        /// A load that fails is not kept: a driver installed later is found
        /// at the next call. Two threads loading at once each get a copy, and
        /// the one not kept is freed, which only lowers the module's count.
        ///
        /// # Errors
        ///
        /// What [`Self::load`] reports.
        pub fn shared() -> Result<&'static Self, HwError> {
            static SHARED: std::sync::OnceLock<Library> = std::sync::OnceLock::new();
            if let Some(library) = SHARED.get() {
                return Ok(library);
            }
            let _ = SHARED.set(Self::load()?);
            SHARED
                .get()
                .ok_or_else(|| HwError::DriverUnavailable("PawnIOLib could not be kept".to_owned()))
        }

        /// Finds and loads PawnIOLib.
        ///
        /// # Errors
        ///
        /// [`HwError::DriverUnavailable`] when PawnIO is not installed or the
        /// library cannot be loaded, [`HwError::LibraryNotFound`] when the
        /// installation has no `PawnIOLib.dll`, [`HwError::LibraryUntrusted`]
        /// when its signature does not hold, or its signer's subject, issuer or
        /// key, or its file version, is not what is pinned (ADR-0234,
        /// ADR-0266), [`HwError::Hresult`] when `pawnio_version` does not say
        /// which interface it speaks, [`HwError::InterfaceUnsupported`] when it
        /// speaks another major than [`super::INTERFACE_MAJOR`], and
        /// [`HwError::SymbolMissing`] when the library lacks one of the entry
        /// points this crate calls. The library is freed again in each case.
        pub fn load() -> Result<Self, HwError> {
            let directory = install_location().ok_or(HwError::DriverUnavailable(
                "PawnIO is not installed".to_owned(),
            ))?;
            let path = directory.join("PawnIOLib.dll");
            if !path.is_file() {
                return Err(HwError::LibraryNotFound(path));
            }
            // The file checked is the file loaded (ADR-0234): held sharing
            // nothing but reading from before the check until the load has
            // returned, so that nobody replaces it in between. Its signer
            // and its version are held to the pin (ADR-0266).
            let held = super::signature::hold(&path)?;
            let (verdict, facts) = super::signature::verify(&path, &held);
            let trust = super::signature::judge(verdict, facts.as_ref()).map_err(|reason| {
                HwError::LibraryUntrusted {
                    path: path.clone(),
                    reason,
                }
            })?;
            let wide_path = wide(&path.to_string_lossy());

            // SAFETY: the path buffer is null terminated and outlives the call.
            // Loading by full path with the search flags restricted to the
            // module's own directory and System32 keeps a planted DLL next to
            // HardwareCockpit's binary out of the picture (threat T7 in the security
            // model).
            let module = unsafe {
                LoadLibraryExW(
                    PCWSTR(wide_path.as_ptr()),
                    None,
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            }
            .map_err(|e| {
                HwError::DriverUnavailable(format!("{} could not be loaded: {e}", path.display()))
            })?;
            // Loaded: the image is mapped, and the file is let go of.
            drop(held);

            // In a closure, so that a symbol that is missing returns from it
            // and not past the `FreeLibrary` below: `resolve!` returns early,
            // and the module used to stay loaded behind an error.
            let resolved = (|| {
                // Asked first, before any other entry point is looked up: the
                // interface decides whether the others are what this crate
                // takes them for. A library of another major is freed below
                // with none of them called - nor resolved, so that one it lacks
                // does not hide why it was refused.
                let version = resolve!(module, "pawnio_version", FnVersion);
                let interface = asked(version)?;
                if !interface.is_spoken() {
                    return Err(HwError::InterfaceUnsupported { version: interface });
                }
                Ok(Self {
                    module,
                    version,
                    open: resolve!(module, "pawnio_open", FnOpen),
                    load: resolve!(module, "pawnio_load", FnLoad),
                    execute: resolve!(module, "pawnio_execute", FnExecute),
                    close: resolve!(module, "pawnio_close", FnClose),
                    trust,
                })
            })();
            if resolved.is_err() {
                // SAFETY: the module was loaded above and nothing holds it -
                // no `Library` was made, so no `Drop` will free it a second
                // time.
                let _ = unsafe { FreeLibrary(module) };
            }
            resolved
        }

        /// How far Windows confirmed the library's signature when it was
        /// loaded: in full, or but for its revocation (ADR-0238).
        pub fn trust(&self) -> super::Trust {
            self.trust
        }

        /// Version reported by the library.
        ///
        /// # Errors
        ///
        /// [`HwError::Hresult`] when `pawnio_version` answers with a failure.
        pub fn version(&self) -> Result<Version, HwError> {
            asked(self.version)
        }

        /// Opens an executor, the handle every module call goes through.
        ///
        /// Requires administrator rights: the driver's access control list
        /// grants only SYSTEM and Administrators.
        ///
        /// Inside this crate only, like loading a module and calling it: what
        /// runs through an executor reaches the hardware, and the verification
        /// gate of ADR-0014 sits in this crate's own types around it. A caller
        /// outside could otherwise go past it.
        pub(crate) fn open_executor(&self) -> Result<Executor<'_>, HwError> {
            let mut handle = HANDLE::default();
            // SAFETY: `handle` is a valid, writable HANDLE for the call; on
            // success the library writes an owned handle into it, which
            // `Executor` closes in `Drop`.
            let hr = unsafe { (self.open)(&raw mut handle) };
            check(hr, "pawnio_open")?;
            Ok(Executor {
                library: self,
                handle,
            })
        }
    }

    impl Drop for Library {
        fn drop(&mut self) {
            // SAFETY: `self.module` came from LoadLibraryExW and is freed
            // exactly once, here. No executor can outlive the library because
            // `Executor` borrows it.
            let _ = unsafe { FreeLibrary(self.module) };
        }
    }

    /// An open PawnIO executor with at most one loaded module.
    #[derive(Debug)]
    pub struct Executor<'lib> {
        library: &'lib Library,
        handle: HANDLE,
    }

    // SAFETY: the handle comes from `pawnio_open` and is an ordinary kernel
    // handle. Windows kernel handles belong to the process, not to the thread
    // that created them, and `DeviceIoControl` may be issued from any thread.
    // Moving an executor to another thread is therefore sound. `Sync` is
    // deliberately **not** claimed: two threads issuing calls at the same time
    // would interleave the stateful index/data port accesses of a chip, which
    // is exactly what the bus lock exists to prevent.
    unsafe impl Send for Executor<'_> {}

    impl Executor<'_> {
        /// Loads a module blob into the executor.
        ///
        /// Callers verify the blob with
        /// [`verify_blob`](super::verify_blob) first; this function does not
        /// know which digest belongs to which module.
        pub(crate) fn load_module(&mut self, blob: &[u8]) -> Result<(), HwError> {
            // SAFETY: `blob` is a valid, readable slice for the duration of the
            // call, and its length is passed alongside the pointer.
            let hr = unsafe { (self.library.load)(self.handle, blob.as_ptr(), blob.len()) };
            check(hr, "pawnio_load")
        }

        /// Calls a function of the loaded module.
        ///
        /// `input` and `output` are counted in **entries**, not bytes - that is
        /// how `PawnIOLib.h` defines the parameters. Returns how many entries
        /// the module wrote - never more than `output` holds: the count comes
        /// from the driver, and a caller slices with it.
        pub(crate) fn execute(
            &self,
            name: &str,
            input: &[u64],
            output: &mut [u64],
        ) -> Result<usize, HwError> {
            #[expect(
                clippy::map_err_ignore,
                reason = "a null byte inside the string is all `NulError` says, and the message says it"
            )]
            let name = std::ffi::CString::new(name)
                .map_err(|_| HwError::Access("function name contains a null byte".to_owned()))?;
            let mut written: usize = 0;

            // SAFETY: the name is null terminated and outlives the call; input
            // and output are valid slices whose entry counts are passed with
            // them; `written` is a valid, writable usize.
            let hr = unsafe {
                (self.library.execute)(
                    self.handle,
                    PCSTR(name.as_ptr().cast()),
                    input.as_ptr(),
                    input.len(),
                    output.as_mut_ptr(),
                    output.len(),
                    &raw mut written,
                )
            };
            check(hr, "pawnio_execute")?;
            Ok(written.min(output.len()))
        }
    }

    impl Drop for Executor<'_> {
        fn drop(&mut self) {
            // SAFETY: the handle came from pawnio_open and is closed exactly
            // once, here. Errors cannot be handled in Drop and would only be
            // noise, so the result is ignored.
            let _ = unsafe { (self.library.close)(self.handle) };
        }
    }

    /// The interface version `version` - PawnIOLib's `pawnio_version` -
    /// reports.
    fn asked(version: FnVersion) -> Result<Version, HwError> {
        let mut raw: u32 = 0;
        // SAFETY: `version` was resolved from a module that stays loaded for
        // the call, and is `HRESULT pawnio_version(PULONG version)`
        // (`PawnIOLib.h`); `raw` is a valid, writable u32 for the duration
        // of the call, and the function only writes the packed version into
        // it.
        let hr = unsafe { version(&raw mut raw) };
        check(hr, "pawnio_version")?;
        Ok(Version::from_raw(raw))
    }

    /// Turns a failed HRESULT into an error that names the call.
    fn check(hr: HRESULT, call: &'static str) -> Result<(), HwError> {
        if hr.is_ok() {
            Ok(())
        } else {
            Err(HwError::Hresult {
                call,
                code: hr.0,
                message: hr.message(),
            })
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{PathBuf, Version};
    use crate::HwError;

    /// Not available outside Windows (ADR-0002).
    pub fn install_location() -> Option<PathBuf> {
        None
    }

    /// Not available outside Windows (ADR-0002).
    pub fn installed_version() -> Option<String> {
        None
    }

    /// Placeholder so the crate compiles for tooling on other systems.
    #[derive(Debug)]
    pub struct Library;

    impl Library {
        /// Always fails outside Windows.
        pub fn shared() -> Result<&'static Self, HwError> {
            Err(HwError::DriverUnavailable(
                "PawnIO only exists on Windows".to_owned(),
            ))
        }

        /// Always fails outside Windows.
        pub fn load() -> Result<Self, HwError> {
            Err(HwError::DriverUnavailable(
                "PawnIO only exists on Windows".to_owned(),
            ))
        }

        /// Always fails outside Windows.
        pub fn version(&self) -> Result<Version, HwError> {
            Err(HwError::DriverUnavailable(
                "PawnIO only exists on Windows".to_owned(),
            ))
        }

        /// Nothing is loaded outside Windows, so nothing was confirmed.
        pub fn trust(&self) -> super::Trust {
            super::Trust::Confirmed
        }
    }
}

#[cfg(windows)]
pub use imp::Executor;
#[cfg(windows)]
pub(crate) use imp::registry_string;
pub use imp::{Library, install_location, installed_version};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_unpacked_from_the_packed_value() {
        // 2.2.0 as PawnIO 2.2.0 reports it
        assert_eq!(
            Version::from_raw((2 << 16) | (2 << 8)),
            Version {
                major: 2,
                minor: 2,
                patch: 0
            }
        );
        assert_eq!(Version::from_raw(0x0003_0409).to_string(), "3.4.9");
    }

    /// Interface 2 is spoken, whatever its minor and patch - what PawnIO 2.2.0
    /// reports, 2.0.0, and a later 2.x -, and no other major, newer or older.
    #[test]
    fn only_interface_2_is_spoken() {
        let version = |major, minor, patch| Version {
            major,
            minor,
            patch,
        };
        assert!(version(2, 0, 0).is_spoken());
        assert!(version(2, 3, 1).is_spoken());
        assert!(version(2, 255, 255).is_spoken());
        assert!(!version(3, 0, 0).is_spoken());
        assert!(!version(1, 9, 9).is_spoken());
        assert!(!version(0, 0, 0).is_spoken());
    }

    #[test]
    fn blob_digest_is_checked() {
        // Well known test vector: SHA-256 of "abc".
        let expected = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert!(verify_blob(b"abc", expected).is_ok());
        assert!(verify_blob(b"abc", &expected.to_ascii_uppercase()).is_ok());

        let wrong = verify_blob(b"abd", expected);
        assert!(matches!(wrong, Err(HwError::BlobMismatch { .. })));
    }

    #[test]
    fn install_location_is_a_directory_or_nothing() {
        // Passes with and without PawnIO installed, so it works in CI too.
        if let Some(path) = install_location() {
            assert!(path.is_dir(), "reported path is not a directory: {path:?}");
            assert!(path.join("PawnIOLib.dll").is_file());
        }
    }

    #[test]
    #[cfg(windows)]
    fn the_programs_folder_is_a_known_folder_that_exists() {
        // The environment is left alone - the tests of this process share it
        // and run in parallel -, so this holds the call to answer a folder
        // that is there.
        let folder = imp::program_files().expect("the known folder");
        assert!(folder.is_absolute(), "{}", folder.display());
        assert!(folder.is_dir(), "{}", folder.display());
    }

    /// Opens the kernel device. Needs administrator rights, because PawnIO
    /// grants access only to SYSTEM and Administrators. Loads no module and
    /// reads no register, so no hardware is touched - but it is the first real
    /// contact with the driver and therefore gated behind `hw-tests`.
    #[test]
    #[cfg(all(windows, feature = "hw-tests"))]
    fn executor_can_be_opened_with_admin_rights() {
        let Some(_) = install_location() else {
            return;
        };
        let library = Library::load().expect("library must load");
        let executor = library
            .open_executor()
            .expect("opening the executor requires administrator rights");
        drop(executor);
    }

    /// The driver checks a module's signature. Measured, not assumed.
    ///
    /// Run on 2026-09-28 against PawnIO in `C:\Program Files\PawnIO`: the
    /// official LpcIO module loaded, and the same blob with one byte changed
    /// at offset 8 came back `0x80090006` - `NTE_BAD_SIGNATURE`.
    ///
    /// That answers what ADR-0064 turns on. Dropping a `.bin` beside the
    /// program is not an attack, because the driver will not load it; and the
    /// replaceability that `08-legal/licences.md` counts as an LGPL obligation
    /// is already limited to modules the PawnIO author signed - by the driver,
    /// not by HardwareCockpit.
    ///
    /// Kept as a test rather than written down and forgotten: this is an
    /// assumption about somebody else's software, and a PawnIO release that
    /// gave it up would take a safeguard with it that nothing here replaces.
    ///
    /// **The control comes first.** A refusal proves nothing unless the same
    /// path accepts the untouched blob a moment earlier: a driver that is not
    /// there refuses everything.
    ///
    /// **Only the prefix is changed, never the payload.** The blob opens with
    /// four bytes of format and then a run of high-entropy bytes that look
    /// like a signature; the bytecode follows. Changing the bytecode would
    /// hand malformed input to an interpreter running in the kernel, which is
    /// a bluescreen looking for a reason. Changing the prefix answers the same
    /// question: if it is checked, this fails.
    #[test]
    #[cfg(all(windows, feature = "hw-tests"))]
    #[expect(
        clippy::print_stderr,
        reason = "a measurement on hardware says what it measured to whoever runs it"
    )]
    fn the_driver_refuses_a_module_whose_prefix_was_changed() {
        // Not skipped when PawnIO is missing, unlike its neighbours. They may
        // be run anywhere; this one is a measurement, and a measurement that
        // quietly passes because the instrument was not plugged in is worse
        // than none - it reads exactly like the answer somebody hoped for.
        let location = install_location().expect(
            "this test is a measurement of the driver and needs PawnIO installed - \
             passing without it would prove nothing",
        );
        eprintln!("PawnIO: {}", location.display());

        let library = Library::load().expect("PawnIO is installed, so the library must load");

        let official = crate::modules::LPC_IO.embedded();
        let mut executor = library
            .open_executor()
            .expect("opening the executor requires administrator rights");
        executor
            .load_module(official)
            .expect("the official module must load - without this the refusal below means nothing");
        eprintln!(
            "control: the official LpcIO module loaded, {} bytes",
            official.len()
        );
        drop(executor);

        // One byte inside the opaque prefix, payload untouched.
        let mut tampered = official.to_vec();
        tampered[8] ^= 0xff;

        let mut executor = library
            .open_executor()
            .expect("opening the executor requires administrator rights");
        match executor.load_module(&tampered) {
            Err(error) => eprintln!("changed at byte 8: the driver refused it - {error}"),
            Ok(()) => panic!(
                "the driver loaded a module whose prefix had been changed. \
                 Then nothing but this program checks what runs in the kernel, \
                 and ADR-0064 has its answer: the override needs a condition."
            ),
        }
    }

    /// The process loads the library once, however often it is asked for. Like
    /// the test below: no hardware, no admin rights, skipped without PawnIO.
    #[test]
    fn the_shared_library_is_one_load() {
        let Some(_) = install_location() else {
            return;
        };
        let first = Library::shared().expect("PawnIO is installed, so the library must load");
        let second = Library::shared().expect("and again");
        assert!(std::ptr::eq(first, second), "the same load both times");
    }

    #[test]
    fn library_reports_a_plausible_version_when_installed() {
        // Loading the library touches no hardware and needs no admin rights;
        // it is skipped when PawnIO is not installed.
        let Some(_) = install_location() else {
            return;
        };
        let library = Library::load().expect("PawnIO is installed, so the library must load");
        let version = library.version().expect("pawnio_version must answer");
        // A library that loads speaks the interface.
        assert_eq!(version.major, INTERFACE_MAJOR, "{version}");
    }
}
