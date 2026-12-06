// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! What Windows says about itself (ADR-0210): its version and build, the
//! firmware it was started by, and the settings that decide whether a kernel
//! driver loads.
//!
//! Read once, by the service, at its start: none of it changes while Windows
//! runs, short of an update, and an update starts Windows again. The power
//! plan, which does change, is in [`crate::power`].
//!
//! Where Windows does not say - a value missing from the registry, a call
//! that fails - the answer is absent rather than guessed (ADR-0026). Nothing
//! here names the person or the machine: no user name, no computer name, no
//! product key, no date of installation (AGENTS.md, section Language).

use std::time::Duration;

/// Where the version's words are (`ProductName`, `DisplayVersion`, `UBR`).
const CURRENT_VERSION: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
/// Whether Secure Boot is on: `UEFISecureBootEnabled`.
const SECURE_BOOT: &str = r"SYSTEM\CurrentControlSet\Control\SecureBoot\State";
/// Whether memory integrity - hypervisor-protected code integrity - is
/// switched on: `Enabled`.
const MEMORY_INTEGRITY: &str =
    r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity";
/// Whether the blocklist of vulnerable drivers is in force:
/// `VulnerableDriverBlocklistEnable`.
const CODE_INTEGRITY: &str = r"SYSTEM\CurrentControlSet\Control\CI\Config";

/// The first build that is Windows 11. `ProductName` says "Windows 10" on
/// Windows 11 as well, so the 11 is taken from the build.
const FIRST_WINDOWS_11: u32 = 22_000;

/// The firmware Windows was started by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Firmware {
    /// UEFI.
    Uefi,
    /// The legacy BIOS.
    Bios,
    /// Windows did not say.
    Unknown,
}

impl Firmware {
    /// The firmware's code, as the protocol carries it: `uefi`, `bios`,
    /// `unknown`.
    pub fn code(self) -> &'static str {
        match self {
            Self::Uefi => "uefi",
            Self::Bios => "bios",
            Self::Unknown => "unknown",
        }
    }
}

/// What Windows says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Os {
    /// Its name with the edition: `Windows 11 Pro`.
    pub name: String,
    /// Its feature update: `24H2`. Absent on a Windows that does not say.
    pub display_version: Option<String>,
    /// Major, minor and build: `10.0.26100`.
    pub version: (u32, u32, u32),
    /// The update revision of the build: `6899` of `26100.6899`.
    pub revision: Option<u32>,
    /// The firmware it was started by.
    pub firmware: Firmware,
    /// Whether Secure Boot is on.
    pub secure_boot: Option<bool>,
    /// Whether memory integrity is switched on.
    pub memory_integrity: Option<bool>,
    /// Whether the blocklist of vulnerable drivers is in force.
    pub driver_blocklist: Option<bool>,
    /// How long ago it was started.
    pub up_for: Duration,
}

/// The registry, as [`described`] asks it - a made-up one in the tests.
pub(crate) trait Registry {
    /// A string value under `HKEY_LOCAL_MACHINE`.
    fn string(&self, key: &str, value: &str) -> Option<String>;
    /// A number value under `HKEY_LOCAL_MACHINE`.
    fn dword(&self, key: &str, value: &str) -> Option<u32>;
}

/// What Windows says about itself, read now.
pub fn read() -> Os {
    described(
        version(),
        firmware(),
        crate::system_uptime(),
        &MachineRegistry,
    )
}

/// The description, from the numbers Windows gives and what the registry
/// says beside them.
pub(crate) fn described(
    version: (u32, u32, u32),
    firmware: Firmware,
    up_for: Duration,
    registry: &dyn Registry,
) -> Os {
    let (major, _, build) = version;
    let product = registry.string(CURRENT_VERSION, "ProductName");
    let name = match product {
        Some(product) if build >= FIRST_WINDOWS_11 && product.starts_with("Windows 10") => {
            product.replacen("Windows 10", "Windows 11", 1)
        }
        Some(product) => product,
        None if build >= FIRST_WINDOWS_11 => "Windows 11".to_owned(),
        None => format!("Windows {major}"),
    };
    // `DisplayVersion` since 20H2; `ReleaseId` before, which said `2009` for
    // the same update and stopped there.
    let display_version = registry
        .string(CURRENT_VERSION, "DisplayVersion")
        .or_else(|| registry.string(CURRENT_VERSION, "ReleaseId"))
        .filter(|said| !said.is_empty());
    let switch = |key: &str, value: &str| registry.dword(key, value).map(|on| on != 0);
    Os {
        name,
        display_version,
        version,
        revision: registry.dword(CURRENT_VERSION, "UBR"),
        firmware,
        secure_boot: switch(SECURE_BOOT, "UEFISecureBootEnabled"),
        memory_integrity: switch(MEMORY_INTEGRITY, "Enabled"),
        driver_blocklist: switch(CODE_INTEGRITY, "VulnerableDriverBlocklistEnable"),
        up_for,
    }
}

/// Major, minor and build, as the kernel gives them.
///
/// `RtlGetVersion` and not `GetVersionEx`: the second answers what the
/// program's manifest claims to support, not what runs.
#[cfg(windows)]
fn version() -> (u32, u32, u32) {
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

    let mut info = OSVERSIONINFOW {
        dwOSVersionInfoSize: u32::try_from(size_of::<OSVERSIONINFOW>()).unwrap_or(0),
        ..OSVERSIONINFOW::default()
    };
    // SAFETY: the structure is this function's, its size is set as the call
    // requires, and nothing else is borrowed across it. The call only fills
    // the structure in.
    let status = unsafe { RtlGetVersion(&raw mut info) };
    if status.is_ok() {
        (info.dwMajorVersion, info.dwMinorVersion, info.dwBuildNumber)
    } else {
        (0, 0, 0)
    }
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
fn version() -> (u32, u32, u32) {
    (0, 0, 0)
}

/// The firmware Windows was started by.
#[cfg(windows)]
fn firmware() -> Firmware {
    use windows::Win32::System::SystemInformation::{
        FIRMWARE_TYPE, FirmwareTypeBios, FirmwareTypeUefi, GetFirmwareType,
    };

    let mut kind = FIRMWARE_TYPE::default();
    // SAFETY: the out parameter is this function's and lives across the call.
    match unsafe { GetFirmwareType(&raw mut kind) } {
        Ok(()) if kind == FirmwareTypeUefi => Firmware::Uefi,
        Ok(()) if kind == FirmwareTypeBios => Firmware::Bios,
        _ => Firmware::Unknown,
    }
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
fn firmware() -> Firmware {
    Firmware::Unknown
}

/// The machine's registry, under `HKEY_LOCAL_MACHINE`, read only.
struct MachineRegistry;

#[cfg(windows)]
impl Registry for MachineRegistry {
    fn string(&self, key: &str, value: &str) -> Option<String> {
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
        use windows::core::PCWSTR;

        let key = crate::wide(key);
        let name = crate::wide(value);
        let mut size = 0u32;
        // SAFETY: both strings are null terminated and outlive the call; no
        // buffer is passed, so the call only says how large one must be.
        let asked = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                None,
                Some(&raw mut size),
            )
        };
        if asked != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut buffer = vec![0u16; usize::try_from(size).ok()?.div_ceil(2)];
        // SAFETY: as above, and the buffer holds `size` bytes, which the call
        // writes no more than; it is this function's for the whole call.
        let read = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_SZ,
                None,
                Some(buffer.as_mut_ptr().cast()),
                Some(&raw mut size),
            )
        };
        if read != ERROR_SUCCESS {
            return None;
        }
        let end = buffer
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(buffer.len());
        String::from_utf16(buffer.get(..end)?).ok()
    }

    fn dword(&self, key: &str, value: &str) -> Option<u32> {
        use windows::Win32::Foundation::ERROR_SUCCESS;
        use windows::Win32::System::Registry::{
            HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW,
        };
        use windows::core::PCWSTR;

        let key = crate::wide(key);
        let name = crate::wide(value);
        let mut read = 0u32;
        let mut size = u32::try_from(size_of::<u32>()).ok()?;
        // SAFETY: both strings are null terminated and outlive the call. The
        // buffer is a `u32` and `size` says so, which is what
        // `RRF_RT_REG_DWORD` requires; nothing else is borrowed across it.
        let answered = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                PCWSTR(key.as_ptr()),
                PCWSTR(name.as_ptr()),
                RRF_RT_REG_DWORD,
                None,
                Some(std::ptr::from_mut(&mut read).cast()),
                Some(&raw mut size),
            )
        };
        (answered == ERROR_SUCCESS).then_some(read)
    }
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
impl Registry for MachineRegistry {
    fn string(&self, _key: &str, _value: &str) -> Option<String> {
        None
    }

    fn dword(&self, _key: &str, _value: &str) -> Option<u32> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// A registry that answers what it was given.
    #[derive(Default)]
    struct MadeUp {
        strings: HashMap<(&'static str, &'static str), &'static str>,
        dwords: HashMap<(&'static str, &'static str), u32>,
    }

    impl Registry for MadeUp {
        fn string(&self, key: &str, value: &str) -> Option<String> {
            self.strings
                .iter()
                .find(|((k, v), _)| *k == key && *v == value)
                .map(|(_, said)| (*said).to_owned())
        }

        fn dword(&self, key: &str, value: &str) -> Option<u32> {
            self.dwords
                .iter()
                .find(|((k, v), _)| *k == key && *v == value)
                .map(|(_, said)| *said)
        }
    }

    fn a_windows_11() -> MadeUp {
        MadeUp {
            strings: HashMap::from([
                ((CURRENT_VERSION, "ProductName"), "Windows 10 Pro"),
                ((CURRENT_VERSION, "DisplayVersion"), "24H2"),
            ]),
            dwords: HashMap::from([
                ((CURRENT_VERSION, "UBR"), 6899),
                ((SECURE_BOOT, "UEFISecureBootEnabled"), 1),
                ((MEMORY_INTEGRITY, "Enabled"), 1),
                ((CODE_INTEGRITY, "VulnerableDriverBlocklistEnable"), 1),
            ]),
        }
    }

    /// ADR-0210: a Windows 11 whose registry still calls itself "Windows 10"
    /// is named by its build.
    #[test]
    fn windows_11_is_named_by_its_build() {
        let os = described(
            (10, 0, 26_100),
            Firmware::Uefi,
            Duration::from_secs(60),
            &a_windows_11(),
        );
        assert_eq!(os.name, "Windows 11 Pro");
        assert_eq!(os.display_version.as_deref(), Some("24H2"));
        assert_eq!(os.revision, Some(6899));
        assert_eq!(
            (os.secure_boot, os.memory_integrity, os.driver_blocklist),
            (Some(true), Some(true), Some(true))
        );

        let ten = described(
            (10, 0, 19_045),
            Firmware::Bios,
            Duration::ZERO,
            &a_windows_11(),
        );
        assert_eq!(ten.name, "Windows 10 Pro", "a Windows 10 stays one");
    }

    /// What the registry does not say is absent, not guessed (ADR-0026);
    /// a switch at nought is off, not absent.
    #[test]
    fn what_windows_does_not_say_is_absent() {
        let os = described(
            (10, 0, 22_631),
            Firmware::Unknown,
            Duration::ZERO,
            &MadeUp::default(),
        );
        assert_eq!(os.name, "Windows 11");
        assert_eq!(os.display_version, None);
        assert_eq!(os.revision, None);
        assert_eq!(
            (os.secure_boot, os.memory_integrity, os.driver_blocklist),
            (None, None, None)
        );

        let off = MadeUp {
            dwords: HashMap::from([((MEMORY_INTEGRITY, "Enabled"), 0)]),
            ..MadeUp::default()
        };
        let os = described((10, 0, 22_631), Firmware::Uefi, Duration::ZERO, &off);
        assert_eq!(os.memory_integrity, Some(false));
    }

    /// A Windows from before `DisplayVersion` names its update by its
    /// `ReleaseId`.
    #[test]
    fn an_older_windows_names_its_update_by_its_release() {
        let older = MadeUp {
            strings: HashMap::from([
                ((CURRENT_VERSION, "ProductName"), "Windows 10 Home"),
                ((CURRENT_VERSION, "ReleaseId"), "1909"),
            ]),
            ..MadeUp::default()
        };
        let os = described((10, 0, 18_363), Firmware::Uefi, Duration::ZERO, &older);
        assert_eq!(os.display_version.as_deref(), Some("1909"));
    }

    /// The machine this runs on answers - read only, and on any Windows.
    #[cfg(windows)]
    #[test]
    fn the_machine_describes_itself() {
        let os = read();
        assert!(os.name.starts_with("Windows"), "{os:?}");
        assert!(os.version.2 > 0, "{os:?}");
    }
}
