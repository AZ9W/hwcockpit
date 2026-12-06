// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Accounts and groups by name and by SID (ADR-0006).
//!
//! The configuration names who may operate besides the administrators by
//! SID (`security.operators`, `data-model.md`, 7): a SID stays the same when
//! an account is renamed and reads the same in every language Windows
//! speaks, where a name does neither - a German Windows calls `BUILTIN`
//! `VORDEFINIERT`. People write and read names, so the window turns one into
//! the other with the two functions here; the service only compares SIDs.

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{ConvertSidToStringSidW, ConvertStringSidToSidW};
use windows::Win32::Security::{LookupAccountNameW, LookupAccountSidW, PSID, SID_NAME_USE};
use windows::core::{HSTRING, PWSTR};

/// The SID of an account or a group, as `S-1-5-…`; `None` where Windows
/// knows no such name.
///
/// `DOMAIN\name` or a name alone, which Windows looks up on this machine and
/// then in its domain.
#[must_use]
pub fn sid_of(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let wide = HSTRING::from(name);
    let mut sid = vec![0u64; 9];
    let mut sid_length = u32::try_from(sid.len() * size_of::<u64>()).unwrap_or(0);
    let mut domain = [0u16; 256];
    let mut domain_length = u32::try_from(domain.len()).unwrap_or(0);
    let mut kind = SID_NAME_USE::default();
    // SAFETY: the name is a null-terminated wide string that lives for the
    // call, the SID buffer holds `sid_length` bytes aligned to eight (a SID
    // has at most 15 sub-authorities: 68 bytes), and the domain buffer is as
    // long as its length says.
    unsafe {
        LookupAccountNameW(
            None,
            &wide,
            Some(PSID(sid.as_mut_ptr().cast())),
            &raw mut sid_length,
            Some(PWSTR(domain.as_mut_ptr())),
            &raw mut domain_length,
            &raw mut kind,
        )
    }
    .ok()?;
    text_of(PSID(sid.as_mut_ptr().cast()))
}

/// The name of a SID given as text, as `DOMAIN\name`; `None` where the text
/// is no SID or Windows knows no name for it - an account deleted since, or
/// one of a domain this machine cannot reach.
#[must_use]
pub fn name_of(sid: &str) -> Option<String> {
    let wide = HSTRING::from(sid.trim());
    let mut parsed = PSID::default();
    // SAFETY: the text is a null-terminated wide string that lives for the
    // call, and `parsed` a valid place for the SID, which is freed below.
    unsafe { ConvertStringSidToSidW(&wide, &raw mut parsed) }.ok()?;
    let name = name_of_sid(parsed);
    // SAFETY: allocated with LocalAlloc by the conversion and not used after
    // this.
    let _ = unsafe { LocalFree(Some(HLOCAL(parsed.0))) };
    name
}

/// The name of a SID, as `DOMAIN\name`; `None` where it has none.
pub(crate) fn name_of_sid(sid: PSID) -> Option<String> {
    let mut name = [0u16; 256];
    let mut name_length = u32::try_from(name.len()).unwrap_or(0);
    let mut domain = [0u16; 256];
    let mut domain_length = u32::try_from(domain.len()).unwrap_or(0);
    let mut kind = SID_NAME_USE::default();
    // SAFETY: the caller holds the SID for the call, and both buffers are as
    // long as the lengths say.
    unsafe {
        LookupAccountSidW(
            None,
            sid,
            Some(PWSTR(name.as_mut_ptr())),
            &raw mut name_length,
            Some(PWSTR(domain.as_mut_ptr())),
            &raw mut domain_length,
            &raw mut kind,
        )
    }
    .ok()?;
    let name = String::from_utf16_lossy(crate::token::reported(&name, name_length));
    let domain = String::from_utf16_lossy(crate::token::reported(&domain, domain_length));
    Some(if domain.is_empty() {
        name
    } else {
        format!("{domain}\\{name}")
    })
}

/// A SID as text, `S-1-5-…`; `None` where it cannot be converted.
pub(crate) fn text_of(sid: PSID) -> Option<String> {
    let mut text = PWSTR::null();
    // SAFETY: the caller holds the SID for the call, and `text` is a valid
    // place for the string, which is freed below after being copied.
    unsafe { ConvertSidToStringSidW(sid, &raw mut text) }.ok()?;
    // SAFETY: on success `text` is a null-terminated wide string.
    let copied = unsafe { text.to_string() }.ok();
    // SAFETY: allocated with LocalAlloc by the conversion and not used after
    // this.
    let _ = unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
    copied
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The well-known SID of the built-in administrators answers with a name
    /// and back - whatever the language calls the group, the SID stays.
    #[test]
    fn a_well_known_sid_turns_into_its_name_and_back() {
        let name = name_of("S-1-5-32-544").expect("the administrators have a name");
        assert!(name.contains('\\'), "{name}");
        assert_eq!(sid_of(&name).as_deref(), Some("S-1-5-32-544"));
    }

    #[test]
    fn what_is_no_sid_or_no_name_answers_nothing() {
        assert_eq!(name_of("not a sid"), None);
        assert_eq!(name_of(""), None);
        assert_eq!(sid_of(""), None);
        assert_eq!(sid_of("NO-SUCH-DOMAIN-0F3A\\nobody-7c21"), None);
    }
}
