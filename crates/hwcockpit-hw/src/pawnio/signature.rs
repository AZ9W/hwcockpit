// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Whose PawnIOLib it is, asked before it is loaded (ADR-0234, ADR-0266).
//!
//! The library runs inside the service, as LocalSystem, in the one process
//! that writes to hardware. The folder it lies in needs administrator rights
//! to change, and that was all that vouched for it. Now Windows is asked
//! first whether its Authenticode signature holds, and what is read off the
//! signer and the file is compared with what is pinned here; where either
//! fails, the library is not loaded and the service goes on as without a
//! driver (F-046).
//!
//! # What is asked
//!
//! `WinVerifyTrust` with `WINTRUST_ACTION_GENERIC_VERIFY_V2`, showing nothing
//! (`WTD_UI_NONE`) and **going to no network**: revocation is looked up in
//! the cache only (`WTD_CACHE_ONLY_URL_RETRIEVAL`), because the service makes
//! no network access (AGENTS.md, rule 7). Whatever it answers other than
//! success is a signature that does not hold, as Windows judges it - a
//! signature timestamped while its certificate was valid holds - with one
//! exception: where Windows could not check the revocation
//! (`CERT_E_REVOCATION_FAILURE`, a machine with no cached revocation data),
//! a library that matches the pin in every other respect is loaded all the
//! same and said as such ([`Trust::RevocationUnchecked`], ADR-0238).
//!
//! # What is pinned
//!
//! Four things, each compared on its own, so that a refusal names each that
//! differs ([`Mismatch`], ADR-0266):
//!
//! - the subject of the primary signer's own certificate - its name,
//!   organisation and country ([`PAWNIO_PUBLISHER`]);
//! - the subject of the certificate that issued it, the second of the chain
//!   Windows built (`PAWNIO_ISSUER`);
//! - the SHA-256 of the signer's public key, its DER `SubjectPublicKeyInfo`,
//!   which must be one of a short list (`PAWNIO_KEYS`), so that a renewal
//!   PawnIO announces can be added before it ships;
//! - the library's file version, at least that of the PawnIO setup HardwareCockpit
//!   carries (`LOWEST_LIBRARY_VERSION`), so that an older library PawnIO's
//!   publisher once signed is refused.
//!
//! What is read comes from the state `WinVerifyTrust` leaves
//! (`WTHelperProvDataFromStateData`) and from the file's version resource;
//! what is decided is decided in [`compare`] and [`judge`], apart from
//! Windows, so that each part can be tested refused alone.
//!
//! A refusal is one of three kinds by what helps ([`Untrusted::refusal`],
//! ADR-0269): a file that is not PawnIO's publisher's, a certificate of the
//! publisher this build does not know yet, or an older library.
//!
//! # The file checked is the file loaded
//!
//! [`hold`] opens it sharing nothing but reading, so that it can be neither
//! written, renamed nor deleted, and the handle is kept until `LoadLibraryExW`
//! has returned (`Library::load` in `pawnio.rs`). The signature is read
//! through that handle, the version by the path of the file held.

/// The parts of a certificate's subject that are pinned: its common name
/// (`CN`), its organisation (`O`) and its country (`C`) (ADR-0266).
///
/// Written as `CN=<name>, O=<organisation>, C=<country>`. Generic over how the parts are kept: the
/// pin's are `&'static str`, what is read off a file is `String`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Subject<S> {
    /// The common name, `CN`.
    pub name: S,
    /// The organisation, `O`.
    pub organisation: S,
    /// The country, `C`.
    pub country: S,
}

impl<S: AsRef<str>> Subject<S> {
    /// Whether every part is the other's, as it stands - case and all.
    fn is<T: AsRef<str>>(&self, other: &Subject<T>) -> bool {
        self.name.as_ref() == other.name.as_ref()
            && self.organisation.as_ref() == other.organisation.as_ref()
            && self.country.as_ref() == other.country.as_ref()
    }
}

impl<S: std::fmt::Display> std::fmt::Display for Subject<S> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "CN={}, O={}, C={}",
            self.name, self.organisation, self.country
        )
    }
}

/// A file version as its version resource carries it: four numbers, the
/// most significant first (`VS_FIXEDFILEINFO`, ADR-0266).
///
/// Ordered number by number, so that `2.10.0.0` is above `2.2.0.0`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileVersion(pub [u16; 4]);

impl FileVersion {
    /// The four numbers out of the two halves `VS_FIXEDFILEINFO` keeps them
    /// in, `dwFileVersionMS` and `dwFileVersionLS`.
    #[cfg_attr(
        all(not(windows), not(test)),
        expect(dead_code, reason = "the version resource is read on Windows")
    )]
    fn from_halves(most: u32, least: u32) -> Self {
        // Neither can fail: a half shifted down, or masked, fits.
        let upper = |half: u32| u16::try_from(half >> 16).unwrap_or(u16::MAX);
        let lower = |half: u32| u16::try_from(half & 0xFFFF).unwrap_or(u16::MAX);
        Self([upper(most), lower(most), upper(least), lower(least)])
    }
}

impl std::fmt::Display for FileVersion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let [major, minor, build, revision] = self.0;
        write!(formatter, "{major}.{minor}.{build}.{revision}")
    }
}

/// The subject PawnIOLib.dll's signer must carry: name, organisation and
/// country (ADR-0234, ADR-0266).
///
/// Read off the library PawnIO 2.2.0 installs, on 2026-11-16 with
/// `Get-AuthenticodeSignature`: Authenticode, valid, signer
/// `CN=namazso.eu, O=namazso, C=HU` among the subject's other parts (the
/// installer's publisher, as `crates/hwcockpit-ui/vendor/pawnio.txt`
/// records it). A subject and not a thumbprint, so that a renewed
/// certificate of the same publisher still holds - where its key is on
/// `PAWNIO_KEYS`.
pub const PAWNIO_PUBLISHER: Subject<&str> = Subject {
    name: "namazso.eu",
    organisation: "namazso",
    country: "HU",
};

/// The subject of the certificate that issued the signer's, as Windows
/// writes an X.500 name with the most specific part first
/// (`CERT_X500_NAME_STR` with `CERT_NAME_STR_REVERSE_FLAG`; ADR-0266).
///
/// Read off the library PawnIO 2.2.0 installs, on 2026-11-16, and the same
/// as `Get-AuthenticodeSignature` names the signer's issuer.
pub(crate) const PAWNIO_ISSUER: &str = "CN=GLOBALTRUST 2015 CODESIGNING 1, OU=GLOBALTRUST Certification Service, O=e-commerce monitoring GmbH, L=Wien, S=Wien, C=AT";

/// The signer's public keys PawnIOLib.dll is taken with: the SHA-256 of the
/// DER `SubjectPublicKeyInfo` of the signer's certificate, lower case hex
/// (ADR-0266).
///
/// A list, so that a renewal PawnIO announces can be added before a release
/// signed with it ships; one with a new key and no entry here is refused
/// until HardwareCockpit carries it. Looked at again before the current
/// certificate's end, 2027-08-05 (`docs/03-hardware/pawnio.md`).
pub(crate) const PAWNIO_KEYS: &[&str] = &[
    // The certificate the library of PawnIO 2.2.0 is signed with, read on
    // 2026-11-16: thumbprint F380DCC9F706E2756A5047B832FFE719E1BC35F5,
    // RSA, valid from 2024-08-02 until 2027-08-05.
    "01dee2f4a93452b0791c05b86a6ce43fa398bf7c52c16a76c0f35e8367911770",
];

/// The lowest file version of PawnIOLib.dll this build loads: the version
/// of the PawnIO setup HardwareCockpit carries (ADR-0266).
///
/// The service cannot read `crates/hwcockpit-ui/vendor/pawnio.txt` when it
/// runs, so the number is kept here, and a test holds it to that file's
/// `version`: a PawnIO update that forgets it fails the tests. The library
/// of PawnIO 2.2.0 carries the file version 2.2.0.0 (read on 2026-11-16).
/// The package's own version, as its installer records it, has a minimum of
/// its own, [`crate::MINIMUM_PAWNIO`] (ADR-0013).
pub(crate) const LOWEST_LIBRARY_VERSION: FileVersion = FileVersion([2, 2, 0, 0]);

/// What a library is held to before it is loaded (ADR-0266).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Pin {
    /// The signer's subject.
    pub(crate) subject: Subject<&'static str>,
    /// The issuing certificate's subject, as `PAWNIO_ISSUER` writes it.
    pub(crate) issuer: &'static str,
    /// The signer's keys accepted, as `PAWNIO_KEYS` writes them.
    pub(crate) keys: &'static [&'static str],
    /// The lowest file version.
    pub(crate) lowest: FileVersion,
}

/// What PawnIOLib.dll is held to (ADR-0266).
pub(crate) const PAWNIO_PIN: Pin = Pin {
    subject: PAWNIO_PUBLISHER,
    issuer: PAWNIO_ISSUER,
    keys: PAWNIO_KEYS,
    lowest: LOWEST_LIBRARY_VERSION,
};

/// What was read off a library whose signer could be read (ADR-0266).
///
/// A part that could not be read is empty, or `None` for the version: it
/// then differs from the pin, and the library is refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Facts {
    /// The subject of the primary signer's own certificate.
    pub(crate) subject: Subject<String>,
    /// The subject of the certificate that issued it.
    pub(crate) issuer: String,
    /// The SHA-256 of the signer's `SubjectPublicKeyInfo`, lower case hex.
    pub(crate) key: String,
    /// The library's file version.
    pub(crate) version: Option<FileVersion>,
}

/// `CERT_E_REVOCATION_FAILURE`, as `WinVerifyTrust` answers it: the
/// signature and its chain hold, and whether a certificate was revoked
/// could not be checked - with revocation looked up in the cache only, on a
/// machine whose cache knows nothing of it (ADR-0238).
///
/// Kept here as a number rather than taken from the `windows` crate, so that
/// [`judge`] and its tests stand on every target.
pub(crate) const REVOCATION_UNCHECKED: i32 = i32::from_ne_bytes(0x800B_010E_u32.to_ne_bytes());

/// How far a library that may be loaded was confirmed (ADR-0238).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// Windows confirmed the signature in full.
    Confirmed,
    /// The library matches the pin, and its signature holds in every
    /// respect but one: whether its certificate was revoked could not be
    /// checked (`REVOCATION_UNCHECKED`). Loaded, and said in the log.
    RevocationUnchecked,
}

/// What Windows answered about a file's signature, sorted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The signature holds.
    Holds,
    /// The file carries none, or cannot carry one.
    Unsigned,
    /// It does not hold: the status `WinVerifyTrust` answered.
    Refused(i32),
}

/// One of the four things a library is held to, and what it was found to
/// be instead (ADR-0266). Each says which of the four it is first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mismatch {
    /// The signer's subject - name, organisation or country - is another.
    Subject {
        /// The subject read off the signer's certificate.
        found: String,
        /// The subject pinned.
        expected: String,
    },
    /// The certificate that issued the signer's is another.
    Issuer {
        /// Its subject, empty where it could not be read.
        found: String,
        /// The subject pinned.
        expected: String,
    },
    /// The signer's public key is none of those pinned.
    Key {
        /// Its SHA-256, empty where it could not be read.
        found: String,
        /// The keys pinned, any of which would do.
        expected: String,
    },
    /// The file version is older than the lowest this build loads, or
    /// could not be read.
    Version {
        /// The version read, if any.
        found: Option<FileVersion>,
        /// The lowest this build loads.
        lowest: FileVersion,
    },
}

impl std::fmt::Display for Mismatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Subject { found, expected } => {
                write!(formatter, "subject \"{found}\", not \"{expected}\"")
            }
            Self::Issuer { found, expected } => {
                write!(formatter, "issuer \"{found}\", not \"{expected}\"")
            }
            Self::Key { found, expected } => {
                write!(formatter, "key \"{found}\", not \"{expected}\"")
            }
            Self::Version {
                found: Some(found),
                lowest,
            } => write!(formatter, "version {found}, older than {lowest}"),
            Self::Version {
                found: None,
                lowest,
            } => write!(formatter, "version unread, at least {lowest} wanted"),
        }
    }
}

/// Why a library was refused (ADR-0234), as `driver.problem` and the log
/// say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Untrusted {
    /// The file carries no Authenticode signature.
    Unsigned,
    /// Windows did not confirm the signature: the status it answered.
    NotValid(i32),
    /// The signature holds, but its signer could not be read.
    NoSigner,
    /// The signature holds, and what was read off the signer and the file
    /// is not what is pinned: each of the four that differs, in the order
    /// subject, issuer, key, version (ADR-0266).
    NotPinned(Vec<Mismatch>),
}

/// Which of three kinds a refusal is, by what helps (ADR-0269): each is
/// said as a warning of its own, and only two of them with the button that
/// installs PawnIO again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The file is not PawnIO's publisher's: it carries no signature, one that
    /// does not hold, one whose signer could not be read, or one under another
    /// subject - replaced or damaged (ADR-0269). Installing PawnIO again puts
    /// it back: `driver_untrusted`.
    Replaced,
    /// The signer's subject is PawnIO's publisher's, and the issuer of its
    /// certificate or its key is not pinned: a certificate this build does
    /// not know yet, as a renewal brings it. What helps is a release of
    /// HardwareCockpit that pins it - not installing PawnIO again, which keeps the
    /// newer one: `driver_certificate_new`.
    CertificateNew,
    /// Everything pinned matches but the file version, which is below the
    /// lowest this build loads, or could not be read: an older PawnIOLib
    /// in PawnIO's folder. Installing the PawnIO HardwareCockpit carries puts the
    /// right one back: `driver_library_outdated`.
    LibraryOutdated,
}

impl Untrusted {
    /// Which kind of refusal this is (ADR-0269): with more than one part off at
    /// once, the signature or the subject first, then the issuer or the key,
    /// then the version - a renewed certificate on an older file is the renewed
    /// certificate.
    ///
    /// A list of mismatches with nothing in it, which `judge` never makes,
    /// is the replaced file: the kind whose words claim the least.
    pub fn refusal(&self) -> Refusal {
        let Self::NotPinned(differing) = self else {
            return Refusal::Replaced;
        };
        let any = |part: fn(&Mismatch) -> bool| differing.iter().any(part);
        if differing.is_empty() || any(|mismatch| matches!(mismatch, Mismatch::Subject { .. })) {
            Refusal::Replaced
        } else if any(|mismatch| matches!(mismatch, Mismatch::Issuer { .. } | Mismatch::Key { .. }))
        {
            Refusal::CertificateNew
        } else {
            Refusal::LibraryOutdated
        }
    }
}

impl std::fmt::Display for Untrusted {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsigned => write!(formatter, "it carries no Authenticode signature"),
            Self::NotValid(status) => write!(
                formatter,
                "Windows did not confirm its signature (0x{status:08X})"
            ),
            Self::NoSigner => write!(formatter, "the signer of its signature could not be read"),
            Self::NotPinned(differing) => {
                write!(formatter, "it is not PawnIO's library as pinned - ")?;
                for (index, mismatch) in differing.iter().enumerate() {
                    if index > 0 {
                        write!(formatter, "; ")?;
                    }
                    write!(formatter, "{mismatch}")?;
                }
                Ok(())
            }
        }
    }
}

/// Each of the four things a library is held to that differs from the pin,
/// in the order subject, issuer, key, version; none where it matches in all
/// four (ADR-0266).
///
/// The subject and the issuer are compared as they stand, case and all; the
/// key must be one of the pin's; the version at least the pin's lowest, and
/// a version that could not be read is not.
pub(crate) fn compare(facts: &Facts, pin: &Pin) -> Vec<Mismatch> {
    let mut differing = Vec::new();
    if !facts.subject.is(&pin.subject) {
        differing.push(Mismatch::Subject {
            found: facts.subject.to_string(),
            expected: pin.subject.to_string(),
        });
    }
    if facts.issuer != pin.issuer {
        differing.push(Mismatch::Issuer {
            found: facts.issuer.clone(),
            expected: pin.issuer.to_owned(),
        });
    }
    if !pin.keys.contains(&facts.key.as_str()) {
        differing.push(Mismatch::Key {
            found: facts.key.clone(),
            expected: pin.keys.join(" or "),
        });
    }
    if facts.version.is_none_or(|version| version < pin.lowest) {
        differing.push(Mismatch::Version {
            found: facts.version,
            lowest: pin.lowest,
        });
    }
    differing
}

/// Whether a library may be loaded, by what Windows answered and what was
/// read off its signer and file: only a signature that holds, from a signer
/// and of a version that match [`PAWNIO_PIN`] in all four parts.
///
/// One answer short of success holds as well (ADR-0238):
/// [`REVOCATION_UNCHECKED`] with everything else matching, which is
/// [`Trust::RevocationUnchecked`]. What an attacker would have to forge - a
/// valid signature by the pinned signer's key - is still checked in full;
/// only the question whether its certificate was withdrawn since stays
/// open. Every other status refuses, and so does that one where anything
/// else differs.
///
/// # Errors
///
/// Why it may not, where it may not.
pub(crate) fn judge(verdict: Verdict, facts: Option<&Facts>) -> Result<Trust, Untrusted> {
    let trust = match verdict {
        Verdict::Holds => Trust::Confirmed,
        Verdict::Refused(REVOCATION_UNCHECKED) => Trust::RevocationUnchecked,
        Verdict::Unsigned => return Err(Untrusted::Unsigned),
        Verdict::Refused(status) => return Err(Untrusted::NotValid(status)),
    };
    let Some(facts) = facts else {
        // No signer read, nothing matched: a signature that holds says so;
        // an unchecked revocation is then the refusal it would be for
        // anybody.
        return Err(match trust {
            Trust::Confirmed => Untrusted::NoSigner,
            Trust::RevocationUnchecked => Untrusted::NotValid(REVOCATION_UNCHECKED),
        });
    };
    let differing = compare(facts, &PAWNIO_PIN);
    if differing.is_empty() {
        Ok(trust)
    } else {
        Err(Untrusted::NotPinned(differing))
    }
}

#[cfg(windows)]
pub(crate) use check::{hold, verify};

#[cfg(windows)]
mod check {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    use windows::Win32::Foundation::{
        CloseHandle, HANDLE, HWND, INVALID_HANDLE_VALUE, TRUST_E_NOSIGNATURE,
        TRUST_E_SUBJECT_FORM_UNKNOWN,
    };
    use windows::Win32::Security::Cryptography::{
        CERT_CONTEXT, CERT_NAME_ATTR_TYPE, CERT_NAME_STR_REVERSE_FLAG, CERT_PUBLIC_KEY_INFO,
        CERT_STRING_TYPE, CERT_X500_NAME_STR, CRYPT_INTEGER_BLOB, CertGetNameStringW,
        CertNameToStrW, CryptEncodeObject, X509_ASN_ENCODING, X509_PUBLIC_KEY_INFO,
        szOID_COMMON_NAME, szOID_COUNTRY_NAME, szOID_ORGANIZATION_NAME,
    };
    use windows::Win32::Security::WinTrust::{
        CRYPT_PROVIDER_SGNR, WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0,
        WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL, WTD_CHOICE_FILE, WTD_REVOKE_WHOLECHAIN,
        WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvCertFromChain,
        WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_SHARE_READ,
        FILE_VER_GET_NEUTRAL, GetFileVersionInfoExW, GetFileVersionInfoSizeExW, OPEN_EXISTING,
        VS_FIXEDFILEINFO, VerQueryValueW,
    };
    use windows::core::{PCSTR, PCWSTR, w};

    use super::{Facts, FileVersion, REVOCATION_UNCHECKED, Subject, Verdict};
    use crate::HwError;

    /// The signature `VS_FIXEDFILEINFO` opens with.
    const FIXED_FILE_INFO_SIGNATURE: u32 = 0xFEEF_04BD;

    /// A file held open, readable by others and by nothing else: it can be
    /// neither written, renamed nor deleted while this lives.
    #[derive(Debug)]
    pub(crate) struct Held(HANDLE);

    impl Drop for Held {
        fn drop(&mut self) {
            // SAFETY: the handle came from CreateFileW and is closed exactly
            // once, here.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }

    /// A path as the null-terminated wide string Windows takes.
    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    /// Opens a file for reading and shares it for reading alone.
    ///
    /// # Errors
    ///
    /// [`HwError::DriverUnavailable`] when it cannot be opened so - a file
    /// somebody else has open for writing, for one.
    pub(crate) fn hold(path: &Path) -> Result<Held, HwError> {
        let name = wide(path);
        // SAFETY: the name is null terminated and outlives the call; no
        // security attributes and no template are passed. On success the
        // handle is owned by `Held`, which closes it.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(name.as_ptr()),
                FILE_GENERIC_READ.0,
                FILE_SHARE_READ,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        }
        .map_err(|error| {
            HwError::DriverUnavailable(format!(
                "{} could not be held for its check: {error}",
                path.display()
            ))
        })?;
        Ok(Held(handle))
    }

    /// Asks Windows whether the signature of the file `held` holds, without
    /// a network and without anything shown, and reads what the pin looks at
    /// (ADR-0266): the subject of its primary signer's own certificate, the
    /// subject of the one that issued it, the signer's key and - where the
    /// signature holds, or holds but for its revocation - the file's
    /// version. `None` where no signer could be read.
    pub(crate) fn verify(path: &Path, held: &Held) -> (Verdict, Option<Facts>) {
        let name = wide(path);
        let mut file = WINTRUST_FILE_INFO {
            cbStruct: size_of_u32::<WINTRUST_FILE_INFO>(),
            pcwszFilePath: PCWSTR(name.as_ptr()),
            hFile: held.0,
            pgKnownSubject: std::ptr::null_mut(),
        };
        let mut data = WINTRUST_DATA {
            cbStruct: size_of_u32::<WINTRUST_DATA>(),
            dwUIChoice: WTD_UI_NONE,
            fdwRevocationChecks: WTD_REVOKE_WHOLECHAIN,
            dwUnionChoice: WTD_CHOICE_FILE,
            Anonymous: WINTRUST_DATA_0 {
                pFile: &raw mut file,
            },
            dwStateAction: WTD_STATEACTION_VERIFY,
            dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
            ..WINTRUST_DATA::default()
        };
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        // No window to show anything over: there is no interactive user.
        let nobody = HWND(INVALID_HANDLE_VALUE.0);
        // SAFETY: `data` and the file information it points at are valid,
        // initialised structures with their sizes set, and both - with the
        // path - outlive the call; the action is a GUID on the stack. The
        // state the call leaves in `data.hWVTStateData` is closed below.
        let status = unsafe { WinVerifyTrust(nobody, &raw mut action, (&raw mut data).cast()) };
        let facts = signer_of(&data);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        // SAFETY: the same structures, now asking the provider to free the
        // state the first call left; nothing reads that state afterwards.
        let _ = unsafe { WinVerifyTrust(nobody, &raw mut action, (&raw mut data).cast()) };
        let verdict = match status {
            0 => Verdict::Holds,
            _ if status == TRUST_E_NOSIGNATURE.0 || status == TRUST_E_SUBJECT_FORM_UNKNOWN.0 => {
                Verdict::Unsigned
            }
            refused => Verdict::Refused(refused),
        };
        // The version resource of a file whose signature does not hold is
        // not parsed at all: nothing would come of it but the refusal it
        // already has.
        let signed = matches!(
            verdict,
            Verdict::Holds | Verdict::Refused(REVOCATION_UNCHECKED)
        );
        let facts = facts.map(|facts| Facts {
            version: if signed { file_version(path) } else { None },
            ..facts
        });
        (verdict, facts)
    }

    /// The size of a structure, as the `cbStruct` Windows wants.
    fn size_of_u32<T>() -> u32 {
        u32::try_from(size_of::<T>()).unwrap_or(u32::MAX)
    }

    /// What the pin looks at of the primary signer, from the state a
    /// verifying call left - all but the version; `None` where there is no
    /// signer with a certificate of its own.
    fn signer_of(data: &WINTRUST_DATA) -> Option<Facts> {
        if data.hWVTStateData.is_invalid() {
            return None;
        }
        // SAFETY: the state handle was left by WinVerifyTrust with
        // `WTD_STATEACTION_VERIFY` and is not closed yet; the call only reads
        // it and answers a pointer into it, or null.
        let provider = unsafe { WTHelperProvDataFromStateData(data.hWVTStateData) };
        if provider.is_null() {
            return None;
        }
        // SAFETY: `provider` points at the provider's data for the state,
        // valid until the state is closed; signer 0, not a countersigner, is
        // the primary signer. The answer is null or points into the same
        // data.
        let signer = unsafe { WTHelperGetProvSignerFromChain(provider, 0, false, 0) };
        if signer.is_null() {
            return None;
        }
        let leaf = certificate(signer, 0)?;
        // SAFETY: `leaf` is a certificate context the provider holds until
        // the state is closed; its information is read, not changed.
        let information = unsafe { (*leaf).pCertInfo };
        // SAFETY: null was checked by `as_ref`; otherwise the pointer is
        // into the same context, valid as long as it is.
        let information = unsafe { information.as_ref() }?;
        let issuer = certificate(signer, 1)
            .and_then(|issuing| {
                // SAFETY: as for the leaf: a context the provider holds
                // until the state is closed.
                let information = unsafe { (*issuing).pCertInfo };
                // SAFETY: null was checked by `as_ref`; otherwise into the
                // same context.
                unsafe { information.as_ref() }
            })
            .map(|information| name_of(&information.Subject))
            .unwrap_or_default();
        Some(Facts {
            subject: Subject {
                name: attribute(leaf, szOID_COMMON_NAME),
                organisation: attribute(leaf, szOID_ORGANIZATION_NAME),
                country: attribute(leaf, szOID_COUNTRY_NAME),
            },
            issuer,
            key: key_of(&information.SubjectPublicKeyInfo),
            version: None,
        })
    }

    /// The certificate at `index` of a signer's chain - 0 its own, 1 the
    /// one that issued it -, not null; `None` past the chain's end.
    ///
    /// Only for a signer [`signer_of`] took from the state of a verifying
    /// call, while that state is open.
    fn certificate(signer: *mut CRYPT_PROVIDER_SGNR, index: u32) -> Option<*const CERT_CONTEXT> {
        // SAFETY: `signer` is a non-null pointer into the provider's data,
        // valid until the state is closed; the call answers null past the
        // end of its chain, or a pointer into the same data.
        let entry = unsafe { WTHelperGetProvCertFromChain(signer, index) };
        // SAFETY: null was checked by `as_ref`; otherwise the pointer is
        // into the provider's data, valid and unchanged until the state is
        // closed.
        let entry = unsafe { entry.as_ref() }?;
        (!entry.pCert.is_null()).then_some(entry.pCert)
    }

    /// The first value of one part of a certificate's subject - `CN`, `O`
    /// or `C` by its object identifier; empty where there is none.
    ///
    /// Only for a certificate [`certificate`] answered, while the state it
    /// came from is open.
    fn attribute(certificate: *const CERT_CONTEXT, part: PCSTR) -> String {
        // SAFETY: `certificate` is a context the provider holds until the
        // state is closed, and `part` a static, null-terminated identifier.
        // Without a buffer the call answers the length the value needs, its
        // terminating null included.
        let length = unsafe {
            CertGetNameStringW(
                certificate,
                CERT_NAME_ATTR_TYPE,
                0,
                Some(part.0.cast()),
                None,
            )
        };
        let Some(mut buffer) = buffer_for(length) else {
            return String::new();
        };
        // SAFETY: the same context and identifier; the buffer holds the
        // length the call asked for, which the binding passes with it.
        let written = unsafe {
            CertGetNameStringW(
                certificate,
                CERT_NAME_ATTR_TYPE,
                0,
                Some(part.0.cast()),
                Some(&mut buffer),
            )
        };
        text_of(&buffer, written)
    }

    /// An encoded X.500 name as Windows writes it, the most specific part
    /// first, as in `CN=GLOBALTRUST 2015 CODESIGNING 1, OU=..., C=AT`.
    fn name_of(name: &CRYPT_INTEGER_BLOB) -> String {
        let kind = CERT_STRING_TYPE(CERT_X500_NAME_STR.0 | CERT_NAME_STR_REVERSE_FLAG);
        // SAFETY: `name` is an encoded name inside a certificate context the
        // provider holds until the state is closed. Without a buffer the call
        // answers the length the text needs, its terminating null included.
        let length = unsafe { CertNameToStrW(X509_ASN_ENCODING, name, kind, None) };
        let Some(mut buffer) = buffer_for(length) else {
            return String::new();
        };
        // SAFETY: the same name; the buffer holds the length the call asked
        // for, which the binding passes with it.
        let written = unsafe { CertNameToStrW(X509_ASN_ENCODING, name, kind, Some(&mut buffer)) };
        text_of(&buffer, written)
    }

    /// The SHA-256 of a public key's DER `SubjectPublicKeyInfo`, lower case
    /// hex - the same bytes `PublicKey.ExportSubjectPublicKeyInfo()` gives
    /// in PowerShell; empty where it could not be encoded.
    fn key_of(key: &CERT_PUBLIC_KEY_INFO) -> String {
        let information = std::ptr::from_ref(key).cast();
        let mut length = 0u32;
        // SAFETY: `information` points at the certificate's public key
        // information, valid while the state is open; without an output
        // buffer the call answers in `length` the size the encoding needs.
        let sized = unsafe {
            CryptEncodeObject(
                X509_ASN_ENCODING,
                X509_PUBLIC_KEY_INFO,
                information,
                None,
                &raw mut length,
            )
        };
        let Some(size) = sized
            .ok()
            .and_then(|()| usize::try_from(length).ok())
            .filter(|&size| size > 0)
        else {
            return String::new();
        };
        let mut encoded = vec![0u8; size];
        // SAFETY: the same information; the buffer holds `length` bytes,
        // which the call is told, and it writes no more and answers in
        // `length` how many it wrote.
        let done = unsafe {
            CryptEncodeObject(
                X509_ASN_ENCODING,
                X509_PUBLIC_KEY_INFO,
                information,
                Some(encoded.as_mut_ptr()),
                &raw mut length,
            )
        };
        if done.is_err() {
            return String::new();
        }
        encoded.truncate(usize::try_from(length).unwrap_or(0));
        crate::pawnio::digest_of(&encoded)
    }

    /// The file version a file's version resource carries, read from the
    /// file itself and not from a language file beside it
    /// (`FILE_VER_GET_NEUTRAL`); `None` where it has none.
    fn file_version(path: &Path) -> Option<FileVersion> {
        let name = wide(path);
        let mut ignored = 0u32;
        // SAFETY: the name is null terminated and outlives the call; the
        // call writes a value nobody uses into `ignored`, and answers the
        // size of the version resource, or 0.
        let size = unsafe {
            GetFileVersionInfoSizeExW(
                FILE_VER_GET_NEUTRAL,
                PCWSTR(name.as_ptr()),
                &raw mut ignored,
            )
        };
        let mut block = vec![0u8; usize::try_from(size).ok().filter(|&size| size > 0)?];
        // SAFETY: the name as above; the block holds `size` bytes, which the
        // call is told, and it writes no more. The file is read as data,
        // none of its code run.
        unsafe {
            GetFileVersionInfoExW(
                FILE_VER_GET_NEUTRAL,
                PCWSTR(name.as_ptr()),
                None,
                size,
                block.as_mut_ptr().cast(),
            )
        }
        .ok()?;
        let mut fixed = std::ptr::null_mut();
        let mut length = 0u32;
        // SAFETY: the block is the version resource the call above filled,
        // and outlives the pointer the query answers into it; the root,
        // `\`, is the fixed information.
        let found = unsafe {
            VerQueryValueW(
                block.as_ptr().cast(),
                w!("\\"),
                &raw mut fixed,
                &raw mut length,
            )
        };
        let whole = usize::try_from(length).ok()? >= size_of::<VS_FIXEDFILEINFO>();
        if !found.as_bool() || fixed.is_null() || !whole {
            return None;
        }
        // SAFETY: `fixed` points into the block, at a structure of the
        // length just checked; read unaligned, since a byte vector promises
        // no alignment.
        let information = unsafe { fixed.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
        (information.dwSignature == FIXED_FILE_INFO_SIGNATURE).then(|| {
            FileVersion::from_halves(information.dwFileVersionMS, information.dwFileVersionLS)
        })
    }

    /// A buffer of the length a sizing call answered, its null included;
    /// `None` where there is nothing but the null.
    fn buffer_for(length: u32) -> Option<Vec<u16>> {
        let length = usize::try_from(length).ok()?;
        (length > 1).then(|| vec![0u16; length])
    }

    /// The text a call wrote into `buffer`, `written` characters with its
    /// terminating null; empty where it is not text.
    fn text_of(buffer: &[u16], written: u32) -> String {
        let length = usize::try_from(written).unwrap_or(0).saturating_sub(1);
        buffer
            .get(..length)
            .and_then(|text| String::from_utf16(text).ok())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What PawnIOLib.dll of PawnIO 2.2.0 carries, as the pin wants it.
    fn matching() -> Facts {
        Facts {
            subject: Subject {
                name: "namazso.eu".to_owned(),
                organisation: "namazso".to_owned(),
                country: "HU".to_owned(),
            },
            issuer: PAWNIO_ISSUER.to_owned(),
            key: "01dee2f4a93452b0791c05b86a6ce43fa398bf7c52c16a76c0f35e8367911770".to_owned(),
            version: Some(FileVersion([2, 2, 0, 0])),
        }
    }

    /// A key no certificate of PawnIO's publisher carries: the SHA-256 of
    /// "abc".
    const ANOTHER_KEY: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    /// ADR-0266: a library that matches the pin in all four - subject,
    /// issuer, key, version - is trusted, and nothing is said against it.
    #[test]
    fn a_library_matching_the_pin_in_all_four_is_trusted() {
        assert_eq!(compare(&matching(), &PAWNIO_PIN), []);
        assert_eq!(
            judge(Verdict::Holds, Some(&matching())),
            Ok(Trust::Confirmed)
        );
        let newer = Facts {
            version: Some(FileVersion([2, 10, 0, 0])),
            ..matching()
        };
        assert_eq!(judge(Verdict::Holds, Some(&newer)), Ok(Trust::Confirmed));
    }

    /// ADR-0266: a subject that differs in its name, its organisation or its
    /// country alone refuses, the rest matching; the parts are compared as they
    /// stand.
    #[test]
    fn a_library_differing_only_in_its_subject_is_refused() {
        let with = |name: &str, organisation: &str, country: &str| Facts {
            subject: Subject {
                name: name.to_owned(),
                organisation: organisation.to_owned(),
                country: country.to_owned(),
            },
            ..matching()
        };
        for facts in [
            with("Somebody Else", "namazso", "HU"),
            with("NAMAZSO.EU", "namazso", "HU"),
            with("namazso.eu.example", "namazso", "HU"),
            with("namazso.eu", "Somebody", "HU"),
            with("namazso.eu", "namazso", "AT"),
            with("namazso.eu", "", "HU"),
        ] {
            let found = facts.subject.to_string();
            assert_eq!(
                judge(Verdict::Holds, Some(&facts)),
                Err(Untrusted::NotPinned(vec![Mismatch::Subject {
                    found,
                    expected: "CN=namazso.eu, O=namazso, C=HU".to_owned(),
                }]))
            );
        }
    }

    /// ADR-0266: a certificate issued by another than the pinned issuer
    /// refuses, the rest matching.
    #[test]
    fn a_library_differing_only_in_its_issuer_is_refused() {
        let facts = Facts {
            issuer: "CN=Somebody's Code Signing CA, O=Somebody, C=XX".to_owned(),
            ..matching()
        };
        assert_eq!(
            compare(&facts, &PAWNIO_PIN),
            [Mismatch::Issuer {
                found: "CN=Somebody's Code Signing CA, O=Somebody, C=XX".to_owned(),
                expected: PAWNIO_ISSUER.to_owned(),
            }]
        );
        assert!(judge(Verdict::Holds, Some(&facts)).is_err());
        let unread = Facts {
            issuer: String::new(),
            ..matching()
        };
        assert!(
            judge(Verdict::Holds, Some(&unread)).is_err(),
            "no issuer read"
        );
    }

    /// ADR-0266: a key that is not on the list refuses, the rest matching - a
    /// certificate made with the publisher's name and issuer but somebody
    /// else's key.
    #[test]
    fn a_library_differing_only_in_its_key_is_refused() {
        let facts = Facts {
            key: ANOTHER_KEY.to_owned(),
            ..matching()
        };
        assert_eq!(
            compare(&facts, &PAWNIO_PIN),
            [Mismatch::Key {
                found: ANOTHER_KEY.to_owned(),
                expected: PAWNIO_KEYS.join(" or "),
            }]
        );
        assert!(judge(Verdict::Holds, Some(&facts)).is_err());
        let upper = Facts {
            key: matching().key.to_ascii_uppercase(),
            ..matching()
        };
        assert!(
            judge(Verdict::Holds, Some(&upper)).is_err(),
            "the key as this crate writes it, lower case"
        );
    }

    /// ADR-0266: a library older than the setup HardwareCockpit carries
    /// refuses, the rest matching, and so does one whose version could not be
    /// read; a newer one does not.
    #[test]
    fn a_library_differing_only_in_its_version_is_refused() {
        let at = |version: Option<[u16; 4]>| Facts {
            version: version.map(FileVersion),
            ..matching()
        };
        for older in [[2, 1, 9, 9], [2, 1, 0, 0], [1, 9, 9, 9], [0, 0, 0, 0]] {
            assert_eq!(
                judge(Verdict::Holds, Some(&at(Some(older)))),
                Err(Untrusted::NotPinned(vec![Mismatch::Version {
                    found: Some(FileVersion(older)),
                    lowest: LOWEST_LIBRARY_VERSION,
                }]))
            );
        }
        assert_eq!(
            judge(Verdict::Holds, Some(&at(None))),
            Err(Untrusted::NotPinned(vec![Mismatch::Version {
                found: None,
                lowest: LOWEST_LIBRARY_VERSION,
            }]))
        );
        for newer in [[2, 2, 0, 0], [2, 2, 0, 1], [2, 3, 0, 0], [3, 0, 0, 0]] {
            assert_eq!(
                judge(Verdict::Holds, Some(&at(Some(newer)))),
                Ok(Trust::Confirmed),
                "{newer:?}"
            );
        }
    }

    /// ADR-0266: every part that differs is named, in the order subject,
    /// issuer, key, version, and the words say which each is.
    #[test]
    fn each_part_that_differs_is_named() {
        let facts = Facts {
            subject: Subject {
                name: "Somebody".to_owned(),
                organisation: "Else".to_owned(),
                country: "XX".to_owned(),
            },
            issuer: "CN=Another CA".to_owned(),
            key: ANOTHER_KEY.to_owned(),
            version: Some(FileVersion([2, 1, 0, 0])),
        };
        let refused = judge(Verdict::Holds, Some(&facts));
        let Err(Untrusted::NotPinned(differing)) = &refused else {
            panic!("refused for its pin: {refused:?}");
        };
        let named: Vec<&str> = differing
            .iter()
            .map(|mismatch| match mismatch {
                Mismatch::Subject { .. } => "subject",
                Mismatch::Issuer { .. } => "issuer",
                Mismatch::Key { .. } => "key",
                Mismatch::Version { .. } => "version",
            })
            .collect();
        assert_eq!(named, ["subject", "issuer", "key", "version"]);
        let said = refused
            .err()
            .map(|reason| reason.to_string())
            .unwrap_or_default();
        assert_eq!(
            said,
            format!(
                "it is not PawnIO's library as pinned - \
                 subject \"CN=Somebody, O=Else, C=XX\", not \"CN=namazso.eu, O=namazso, C=HU\"; \
                 issuer \"CN=Another CA\", not \"{PAWNIO_ISSUER}\"; \
                 key \"{ANOTHER_KEY}\", not \"{}\"; \
                 version 2.1.0.0, older than 2.2.0.0",
                PAWNIO_KEYS.join(" or ")
            )
        );
        assert_eq!(
            Mismatch::Version {
                found: None,
                lowest: LOWEST_LIBRARY_VERSION
            }
            .to_string(),
            "version unread, at least 2.2.0.0 wanted"
        );
    }

    /// The kind of refusal a library is judged to, by what was read off it
    /// and what Windows answered.
    fn kind_of(verdict: Verdict, facts: Option<&Facts>) -> Refusal {
        match judge(verdict, facts) {
            Err(reason) => reason.refusal(),
            Ok(trust) => panic!("refused, not {trust:?}"),
        }
    }

    /// ADR-0269: a file that is not PawnIO's publisher's - no signature, one
    /// that does not hold, no signer read, another subject - is the replaced
    /// file; the publisher's subject under another issuer or with another key
    /// is the certificate this build does not know; everything but the version
    /// matching is the older library.
    #[test]
    fn each_refusal_alone_is_told_by_what_helps() {
        let revoked = i32::from_ne_bytes(0x800B_010C_u32.to_ne_bytes());
        assert_eq!(Untrusted::Unsigned.refusal(), Refusal::Replaced);
        assert_eq!(Untrusted::NotValid(revoked).refusal(), Refusal::Replaced);
        assert_eq!(
            Untrusted::NotValid(REVOCATION_UNCHECKED).refusal(),
            Refusal::Replaced
        );
        assert_eq!(Untrusted::NoSigner.refusal(), Refusal::Replaced);
        assert_eq!(
            kind_of(Verdict::Unsigned, Some(&matching())),
            Refusal::Replaced
        );
        assert_eq!(kind_of(Verdict::Holds, None), Refusal::Replaced);

        let another_name = Facts {
            subject: Subject {
                name: "Somebody Else".to_owned(),
                ..matching().subject
            },
            ..matching()
        };
        assert_eq!(
            kind_of(Verdict::Holds, Some(&another_name)),
            Refusal::Replaced
        );
        let another_issuer = Facts {
            issuer: "CN=Another CA".to_owned(),
            ..matching()
        };
        assert_eq!(
            kind_of(Verdict::Holds, Some(&another_issuer)),
            Refusal::CertificateNew
        );
        let another_key = Facts {
            key: ANOTHER_KEY.to_owned(),
            ..matching()
        };
        assert_eq!(
            kind_of(Verdict::Holds, Some(&another_key)),
            Refusal::CertificateNew
        );
        // Through an unchecked revocation as well: it holds only where all
        // four match, and is refused by the part that does not.
        assert_eq!(
            kind_of(Verdict::Refused(REVOCATION_UNCHECKED), Some(&another_key)),
            Refusal::CertificateNew
        );
        for version in [Some(FileVersion([2, 1, 0, 0])), None] {
            let older = Facts {
                version,
                ..matching()
            };
            assert_eq!(
                kind_of(Verdict::Holds, Some(&older)),
                Refusal::LibraryOutdated,
                "{version:?}"
            );
        }
    }

    /// ADR-0269: with more than one part off, the signature or the subject
    /// first, then the issuer or the key, then the version.
    #[test]
    fn more_than_one_part_off_is_told_by_the_first_in_order() {
        let subject = Mismatch::Subject {
            found: "CN=Somebody, O=Else, C=XX".to_owned(),
            expected: PAWNIO_PUBLISHER.to_string(),
        };
        let issuer = Mismatch::Issuer {
            found: "CN=Another CA".to_owned(),
            expected: PAWNIO_ISSUER.to_owned(),
        };
        let key = Mismatch::Key {
            found: ANOTHER_KEY.to_owned(),
            expected: PAWNIO_KEYS.join(" or "),
        };
        let version = Mismatch::Version {
            found: Some(FileVersion([2, 1, 0, 0])),
            lowest: LOWEST_LIBRARY_VERSION,
        };
        let told = |parts: &[&Mismatch]| {
            Untrusted::NotPinned(parts.iter().map(|&part| part.clone()).collect()).refusal()
        };
        assert_eq!(told(&[&subject, &key]), Refusal::Replaced);
        assert_eq!(told(&[&subject, &version]), Refusal::Replaced);
        assert_eq!(
            told(&[&subject, &issuer, &key, &version]),
            Refusal::Replaced
        );
        assert_eq!(told(&[&key, &version]), Refusal::CertificateNew);
        assert_eq!(told(&[&issuer, &version]), Refusal::CertificateNew);
        assert_eq!(told(&[&issuer, &key]), Refusal::CertificateNew);
        assert_eq!(told(&[&issuer]), Refusal::CertificateNew);
        assert_eq!(told(&[&version]), Refusal::LibraryOutdated);
        // None at all, which `judge` never makes: the kind that claims the
        // least.
        assert_eq!(told(&[]), Refusal::Replaced);

        // The same, from what was read off a file: a renewed certificate on
        // an older file is the renewed certificate.
        let renewed_and_older = Facts {
            key: ANOTHER_KEY.to_owned(),
            version: Some(FileVersion([2, 1, 0, 0])),
            ..matching()
        };
        assert_eq!(
            kind_of(Verdict::Holds, Some(&renewed_and_older)),
            Refusal::CertificateNew
        );
        let another_name_and_key = Facts {
            subject: Subject {
                name: "Somebody Else".to_owned(),
                ..matching().subject
            },
            key: ANOTHER_KEY.to_owned(),
            ..matching()
        };
        assert_eq!(
            kind_of(Verdict::Holds, Some(&another_name_and_key)),
            Refusal::Replaced
        );
    }

    /// ADR-0266: the keys are a list, so that a renewal can be added before it
    /// ships - each key on it is taken, and only those.
    #[test]
    fn a_renewed_key_on_the_list_is_taken_beside_the_current_one() {
        static RENEWED: [&str; 2] = [
            "01dee2f4a93452b0791c05b86a6ce43fa398bf7c52c16a76c0f35e8367911770",
            ANOTHER_KEY,
        ];
        let renewed = Pin {
            keys: &RENEWED,
            ..PAWNIO_PIN
        };
        assert_eq!(compare(&matching(), &renewed), []);
        let with_the_new_key = Facts {
            key: ANOTHER_KEY.to_owned(),
            ..matching()
        };
        assert_eq!(compare(&with_the_new_key, &renewed), []);
        let with_a_third = Facts {
            key: "0".repeat(64),
            ..matching()
        };
        assert_eq!(compare(&with_a_third, &renewed).len(), 1);
    }

    /// The keys on the list are SHA-256 digests as this crate writes them -
    /// 64 hex digits, lower case - and none twice.
    #[test]
    fn the_pinned_keys_are_sha_256_digests_in_lower_case() {
        assert_ne!(PAWNIO_KEYS, [""; 0], "an empty list refuses every library");
        for (index, key) in PAWNIO_KEYS.iter().enumerate() {
            assert_eq!(key.len(), 64, "{key}");
            assert!(
                key.chars()
                    .all(|digit| digit.is_ascii_digit() || ('a'..='f').contains(&digit)),
                "{key}"
            );
            assert!(!PAWNIO_KEYS[..index].contains(key), "{key} twice");
        }
    }

    /// ADR-0266: the lowest library version is the version of the PawnIO setup
    /// HardwareCockpit carries - so that a PawnIO update that forgets this
    /// constant fails here.
    #[test]
    fn the_lowest_library_version_is_the_carried_setup_s() {
        let record = include_str!("../../../hwcockpit-ui/vendor/pawnio.txt");
        let carried = record
            .lines()
            .find_map(|line| line.strip_prefix("version="))
            .expect("pawnio.txt names its version");
        let numbers: Vec<u16> = carried
            .trim()
            .split('.')
            .map(|number| number.parse::<u16>().expect("a number"))
            .collect();
        assert_eq!(
            numbers, LOWEST_LIBRARY_VERSION.0,
            "crates/hwcockpit-ui/vendor/pawnio.txt carries PawnIO {carried}: \
             LOWEST_LIBRARY_VERSION in crates/hwcockpit-hw/src/pawnio/signature.rs \
             follows it (ADR-0266)"
        );
    }

    /// A file version is put together from its two halves, the most
    /// significant number first, and ordered number by number.
    #[test]
    fn a_file_version_is_read_from_its_halves_and_ordered_by_number() {
        assert_eq!(
            FileVersion::from_halves(0x0002_0002, 0x0000_0000),
            FileVersion([2, 2, 0, 0])
        );
        assert_eq!(
            FileVersion::from_halves(0x000A_0000, 0x6720_0001).to_string(),
            "10.0.26400.1"
        );
        assert!(FileVersion([2, 10, 0, 0]) > FileVersion([2, 2, 0, 0]));
        assert!(FileVersion([2, 1, 65535, 65535]) < FileVersion([2, 2, 0, 0]));
    }

    /// A signature that does not hold is refused whatever it names, and a
    /// file without one is refused as unsigned.
    #[test]
    fn a_signature_that_does_not_hold_is_refused_whoever_it_names() {
        assert_eq!(
            judge(Verdict::Unsigned, Some(&matching())),
            Err(Untrusted::Unsigned)
        );
        assert_eq!(judge(Verdict::Unsigned, None), Err(Untrusted::Unsigned));
        let revoked = i32::from_ne_bytes(0x800B_010C_u32.to_ne_bytes());
        assert_eq!(
            judge(Verdict::Refused(revoked), Some(&matching())),
            Err(Untrusted::NotValid(revoked))
        );
        assert_eq!(
            Untrusted::NotValid(revoked).to_string(),
            "Windows did not confirm its signature (0x800B010C)"
        );
        assert_eq!(judge(Verdict::Holds, None), Err(Untrusted::NoSigner));
    }

    /// A revocation Windows could not check holds where everything else matches
    /// the pin, and nowhere else; every other status still refuses (ADR-0238,
    /// kept by ADR-0266).
    #[test]
    fn an_unchecked_revocation_holds_only_where_everything_else_matches() {
        assert_eq!(
            judge(Verdict::Refused(REVOCATION_UNCHECKED), Some(&matching())),
            Ok(Trust::RevocationUnchecked)
        );
        let another_key = Facts {
            key: ANOTHER_KEY.to_owned(),
            ..matching()
        };
        let older = Facts {
            version: Some(FileVersion([2, 1, 0, 0])),
            ..matching()
        };
        let another_name = Facts {
            subject: Subject {
                name: "Somebody Else".to_owned(),
                ..matching().subject
            },
            ..matching()
        };
        for facts in [another_key, older, another_name] {
            assert!(
                matches!(
                    judge(Verdict::Refused(REVOCATION_UNCHECKED), Some(&facts)),
                    Err(Untrusted::NotPinned(_))
                ),
                "{facts:?}"
            );
        }
        assert_eq!(
            judge(Verdict::Refused(REVOCATION_UNCHECKED), None),
            Err(Untrusted::NotValid(REVOCATION_UNCHECKED)),
            "no signer read, nothing matched"
        );
        // Its neighbours are not it: revoked (0x800B010C), the revocation
        // server offline (0x80092013), no revocation check (0x80092012).
        for status in [0x800B_010C_u32, 0x8009_2013, 0x8009_2012] {
            let status = i32::from_ne_bytes(status.to_ne_bytes());
            assert_eq!(
                judge(Verdict::Refused(status), Some(&matching())),
                Err(Untrusted::NotValid(status))
            );
        }
    }

    /// The number kept here is the one Windows answers.
    #[test]
    #[cfg(windows)]
    fn the_unchecked_revocation_is_windows_status() {
        assert_eq!(
            REVOCATION_UNCHECKED,
            windows::Win32::Foundation::CERT_E_REVOCATION_FAILURE.0
        );
    }

    /// A library file that carries no signature - this test's own program,
    /// a PE file nobody signed, stands in for one - is refused as unsigned.
    #[test]
    #[cfg(windows)]
    fn an_unsigned_program_is_refused() {
        let program = std::env::current_exe().expect("the test's own program");
        let held = hold(&program).expect("held for reading");
        let (verdict, facts) = verify(&program, &held);
        assert_eq!(verdict, Verdict::Unsigned, "{facts:?}");
        assert_eq!(judge(verdict, facts.as_ref()), Err(Untrusted::Unsigned));
    }

    /// What the pin looks at is read off a file Windows carries with an
    /// Authenticode signature of its own - the signature stub of its
    /// malware protection, where it is there; skipped elsewhere -, and the
    /// file is refused for each part but its version (ADR-0266).
    #[test]
    #[cfg(windows)]
    fn the_facts_of_a_program_windows_signs_are_read_and_refused() {
        let Some(system_root) = std::env::var_os("SystemRoot") else {
            return;
        };
        let program = std::path::Path::new(&system_root).join(r"System32\MpSigStub.exe");
        if !program.is_file() {
            return;
        }
        let held = hold(&program).expect("held for reading");
        let (verdict, facts) = verify(&program, &held);
        assert!(
            matches!(
                verdict,
                Verdict::Holds | Verdict::Refused(REVOCATION_UNCHECKED)
            ),
            "{verdict:?}"
        );
        let facts = facts.expect("its signer read");
        assert_eq!(facts.subject.organisation, "Microsoft Corporation");
        assert_eq!(facts.subject.country, "US");
        assert!(facts.subject.name.starts_with("Microsoft"), "{facts:?}");
        assert!(facts.issuer.starts_with("CN=Microsoft"), "{facts:?}");
        assert!(facts.issuer.ends_with("C=US"), "{facts:?}");
        assert_eq!(facts.key.len(), 64, "{facts:?}");
        assert!(facts.version.is_some(), "{facts:?}");
        let differing = compare(&facts, &PAWNIO_PIN);
        assert!(
            matches!(
                differing.as_slice(),
                [
                    Mismatch::Subject { .. },
                    Mismatch::Issuer { .. },
                    Mismatch::Key { .. },
                    ..
                ]
            ),
            "{differing:?}"
        );
    }

    /// While a file is held for its check nobody may write, rename or delete
    /// it; it may still be read, as the loader reads it. Let go, it may.
    #[test]
    #[cfg(windows)]
    fn a_held_file_can_be_read_and_not_replaced() {
        let path = std::env::temp_dir().join(format!(
            "hwcockpit-held-{}-{:?}.bin",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::write(&path, b"MZ").expect("a scratch file");
        let held = hold(&path).expect("held for reading");
        assert_eq!(std::fs::read(&path).expect("still readable"), b"MZ");
        assert!(
            std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .is_err(),
            "written while held"
        );
        assert!(
            std::fs::rename(&path, path.with_extension("moved")).is_err(),
            "renamed while held"
        );
        assert!(std::fs::remove_file(&path).is_err(), "deleted while held");
        drop(held);
        std::fs::remove_file(&path).expect("deleted once let go");
    }

    /// The library PawnIO installs carries a valid signature and matches the
    /// pin in all four - where PawnIO is installed; skipped elsewhere. Asked
    /// through the file held as `Library::load` holds it, with no network.
    /// The key hashed here is held to the one `Get-AuthenticodeSignature`
    /// gave for the same file (`PAWNIO_KEYS`).
    #[test]
    #[cfg(windows)]
    fn the_installed_library_is_its_publisher_s() {
        let Some(folder) = super::super::install_location() else {
            return;
        };
        let library = folder.join("PawnIOLib.dll");
        let held = hold(&library).expect("held for reading");
        let (verdict, facts) = verify(&library, &held);
        assert!(
            matches!(
                verdict,
                Verdict::Holds | Verdict::Refused(REVOCATION_UNCHECKED)
            ),
            "{verdict:?} {facts:?}"
        );
        let facts = facts.expect("its signer read");
        assert_eq!(compare(&facts, &PAWNIO_PIN), [], "{facts:?}");
        assert!(judge(verdict, Some(&facts)).is_ok());
    }
}
