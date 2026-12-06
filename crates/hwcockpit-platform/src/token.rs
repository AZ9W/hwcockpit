// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Reading an access token: who it belongs to and what it is a member of.
//!
//! The five steps the security model lays out for deciding a caller's rights
//! (`docs/02-architecture/security-model.md`, 3.2) end here. This module
//! answers the factual half - the account, membership of the administrators
//! group, and whether the token is elevated - and says nothing about what any
//! of that permits.
//!
//! # The filtered token
//!
//! An administrator who is not running elevated has a token with the
//! administrators group *disabled*, so asking it directly answers no. Windows
//! keeps the unfiltered token linked to it, and the question has to be put to
//! that one as well. Missing this would mean every administrator looked like
//! an ordinary user until they accepted a UAC prompt - which is exactly the
//! prompt the operate level is meant to avoid.

use windows::Win32::Foundation::HANDLE;

use crate::PlatformError;
use crate::pipe::ClientIdentity;

/// Describes an access token.
pub(crate) fn describe(token: HANDLE) -> Result<ClientIdentity, PlatformError> {
    let user = account_of(token)?;
    let elevated = is_elevated_token(token)?;
    let administrator = is_administrator(token)?;
    // Not a reason to refuse the connection: a client whose SIDs cannot be
    // read is one that is granted nothing through them.
    let sids = sids_of(token).unwrap_or_default();

    Ok(ClientIdentity {
        user,
        administrator,
        elevated,
        sids,
    })
}

/// The SIDs a token stands for, as text: its account's, then every group
/// enabled in it.
///
/// Only enabled groups: a group the token carries for denying - the
/// administrators in a filtered token - grants nothing.
fn sids_of(token: HANDLE) -> Result<Vec<String>, PlatformError> {
    use windows::Win32::Security::{TOKEN_USER, TokenUser};

    let buffer = token_information(token, TokenUser)?;
    let user = buffer.view::<TOKEN_USER>()?;
    let mut sids: Vec<String> = crate::account::text_of(user.User.Sid).into_iter().collect();
    sids.extend(groups_of(token)?);
    Ok(sids)
}

/// The groups enabled in a token, as SIDs in text.
fn groups_of(token: HANDLE) -> Result<Vec<String>, PlatformError> {
    use windows::Win32::Security::{SID_AND_ATTRIBUTES, TOKEN_GROUPS, TokenGroups};

    // The two attribute bits of a group in a token, `SE_GROUP_ENABLED` and
    // `SE_GROUP_USE_FOR_DENY_ONLY` (Microsoft Learn, "SID_AND_ATTRIBUTES";
    // winnt.h). Spelled out here rather than taking in a feature of the
    // `windows` crate for two numbers.
    const SE_GROUP_ENABLED: u32 = 0x0000_0004;
    const SE_GROUP_USE_FOR_DENY_ONLY: u32 = 0x0000_0010;

    let buffer = token_information(token, TokenGroups)?;
    let header = buffer.view::<TOKEN_GROUPS>()?;
    let count = header.GroupCount as usize;
    // Checked against what Windows wrote rather than trusted, as for the
    // privileges below.
    let entries: &[SID_AND_ATTRIBUTES] =
        buffer.entries(std::mem::offset_of!(TOKEN_GROUPS, Groups), count)?;

    Ok(entries
        .iter()
        .filter(|entry| {
            entry.Attributes & SE_GROUP_ENABLED != 0
                && entry.Attributes & SE_GROUP_USE_FOR_DENY_ONLY == 0
        })
        .filter_map(|entry| crate::account::text_of(entry.Sid))
        .collect())
}

/// A token handle, closed when dropped.
///
/// Every token this crate opens is held in one from the moment the call that
/// opened it succeeded. They used to be closed by hand on each way out, and
/// a way out added later - an early return, a `?`, a panic in between -
/// would have kept the handle open for the rest of the process.
pub(crate) struct Token(HANDLE);

impl Token {
    /// Takes over a token handle that a call just opened: it is closed when
    /// this is dropped, and must not be closed anywhere else.
    pub(crate) fn new(handle: HANDLE) -> Self {
        Self(handle)
    }

    /// The handle, for a call that reads the token. Valid while `self` is.
    pub(crate) fn handle(&self) -> HANDLE {
        self.0
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;

        if !self.0.is_invalid() {
            // SAFETY: the handle was handed over to this value alone when the
            // call that opened it succeeded (`Token::new`), and nothing uses
            // it after this point.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// The account a token belongs to, as `DOMAIN\user`.
fn account_of(token: HANDLE) -> Result<String, PlatformError> {
    use windows::Win32::Security::{LookupAccountSidW, SID_NAME_USE};
    use windows::Win32::Security::{TOKEN_USER, TokenUser};
    use windows::core::PWSTR;

    let buffer = token_information(token, TokenUser)?;
    // TokenUser fills the buffer with a TOKEN_USER followed by the SID it
    // points at.
    let user = buffer.view::<TOKEN_USER>()?;

    let mut name = [0u16; 256];
    let mut name_length = u32::try_from(name.len()).unwrap_or(0);
    let mut domain = [0u16; 256];
    let mut domain_length = u32::try_from(domain.len()).unwrap_or(0);
    let mut kind = SID_NAME_USE::default();

    // SAFETY: the SID comes from the token information above, and both buffers
    // are as long as the lengths say.
    unsafe {
        LookupAccountSidW(
            None,
            user.User.Sid,
            Some(PWSTR(name.as_mut_ptr())),
            &raw mut name_length,
            Some(PWSTR(domain.as_mut_ptr())),
            &raw mut domain_length,
            &raw mut kind,
        )
    }
    .map_err(|error| PlatformError::Call {
        call: "LookupAccountSid",
        source: std::io::Error::from(error),
    })?;

    let name = String::from_utf16_lossy(reported(&name, name_length));
    let domain = String::from_utf16_lossy(reported(&domain, domain_length));
    Ok(format!("{domain}\\{name}"))
}

/// The characters a call says it wrote, never more than the buffer holds.
///
/// The length comes from Windows. It is right, and a slice taken with it would
/// still panic the one time it is not - in the service, where a panic is not
/// allowed (AGENTS.md, rule 5).
pub(crate) fn reported(buffer: &[u16], length: u32) -> &[u16] {
    let length = usize::try_from(length)
        .unwrap_or(usize::MAX)
        .min(buffer.len());
    buffer.get(..length).unwrap_or_default()
}

/// Whether a token is elevated.
fn is_elevated_token(token: HANDLE) -> Result<bool, PlatformError> {
    use windows::Win32::Security::{TOKEN_ELEVATION, TokenElevation};

    let buffer = token_information(token, TokenElevation)?;
    let elevation = buffer.view::<TOKEN_ELEVATION>()?;
    Ok(elevation.TokenIsElevated != 0)
}

/// Whether a token belongs to a local administrator.
///
/// Asks the token, and then its linked token - see the module documentation
/// for why the second question is the one that matters most of the time.
fn is_administrator(token: HANDLE) -> Result<bool, PlatformError> {
    if in_administrators(token)? {
        return Ok(true);
    }

    let Some(linked) = linked_token(token) else {
        return Ok(false);
    };
    in_administrators(linked.handle())
}

/// Whether the administrators group is present and enabled in a token.
fn in_administrators(token: HANDLE) -> Result<bool, PlatformError> {
    use windows::Win32::Security::{
        CheckTokenMembership, CreateWellKnownSid, PSID, WinBuiltinAdministratorsSid,
    };

    let mut sid = vec![0u8; 68];
    let mut length = u32::try_from(sid.len()).unwrap_or(0);
    // SAFETY: `sid` is `length` bytes long and receives the well known SID.
    unsafe {
        CreateWellKnownSid(
            WinBuiltinAdministratorsSid,
            None,
            Some(PSID(sid.as_mut_ptr().cast())),
            &raw mut length,
        )
    }
    .map_err(|error| PlatformError::Call {
        call: "CreateWellKnownSid",
        source: std::io::Error::from(error),
    })?;

    let mut member = false.into();
    // SAFETY: the SID was just built and `member` is a valid place for the
    // answer. The token must be an impersonation token, which every caller
    // here passes.
    unsafe { CheckTokenMembership(Some(token), PSID(sid.as_mut_ptr().cast()), &raw mut member) }
        .map_err(|error| PlatformError::Call {
            call: "CheckTokenMembership",
            source: std::io::Error::from(error),
        })?;

    Ok(member.as_bool())
}

/// The unfiltered token linked to a filtered one, as an impersonation token.
///
/// `None` when there is none, which is the ordinary case for a token that was
/// never filtered.
fn linked_token(token: HANDLE) -> Option<Token> {
    use windows::Win32::Security::{
        DuplicateToken, SecurityIdentification, TOKEN_LINKED_TOKEN, TokenLinkedToken,
    };

    // `None` on any failure, which reads as "not an administrator": fewer
    // rights rather than more is the side to be wrong on.
    let buffer = token_information(token, TokenLinkedToken).ok()?;
    let linked = buffer.view::<TOKEN_LINKED_TOKEN>().ok()?;
    if linked.LinkedToken.is_invalid() {
        return None;
    }
    // Handed over by GetTokenInformation, and this function's to close
    // whatever happens next.
    let linked = Token::new(linked.LinkedToken);

    // Membership can only be checked against an impersonation token. Windows
    // hands the linked token out as a primary token only to a caller holding
    // `SeTcbPrivilege`, and to any other as an impersonation token at
    // identification level. No process of HardwareCockpit's holds that privilege -
    // the service keeps `SeChangeNotifyPrivilege` alone (`PRIVILEGES` in
    // `crates/hwcockpitd/src/install.rs`) - so it arrives as the second. The
    // duplicate keeps this from depending on that: an impersonation token at
    // identification level either way.
    let mut duplicate = HANDLE::default();
    // SAFETY: the linked token is valid and `duplicate` is a valid place for
    // the result.
    let duplicated =
        unsafe { DuplicateToken(linked.handle(), SecurityIdentification, &raw mut duplicate) };

    duplicated.ok().map(|()| Token::new(duplicate))
}

/// The privileges a token holds, by name, and whether each is switched on.
pub(crate) fn privileges_of(token: HANDLE) -> Result<Vec<crate::Privilege>, PlatformError> {
    use windows::Win32::Security::{
        LUID_AND_ATTRIBUTES, LookupPrivilegeNameW, SE_PRIVILEGE_ENABLED, TOKEN_PRIVILEGES,
        TokenPrivileges,
    };
    use windows::core::{PCWSTR, PWSTR};

    let buffer = token_information(token, TokenPrivileges)?;
    let header = buffer.view::<TOKEN_PRIVILEGES>()?;
    let count = header.PrivilegeCount as usize;
    // The entries follow the count inside the same buffer. Checked against what
    // Windows wrote rather than trusted: a count the buffer cannot hold would
    // be a slice over memory that does not belong to it.
    let entries: &[LUID_AND_ATTRIBUTES] =
        buffer.entries(std::mem::offset_of!(TOKEN_PRIVILEGES, Privileges), count)?;

    let mut privileges = Vec::with_capacity(count);
    for entry in entries {
        let mut name = [0u16; 64];
        let mut length = u32::try_from(name.len()).unwrap_or(0);
        // SAFETY: the LUID is one Windows handed out; `name` holds `length`
        // wide characters, and `length` is a valid place for the answer.
        let found = unsafe {
            LookupPrivilegeNameW(
                PCWSTR::null(),
                &raw const entry.Luid,
                Some(PWSTR(name.as_mut_ptr())),
                &raw mut length,
            )
        };
        let name = match found {
            Ok(()) => String::from_utf16_lossy(reported(&name, length)),
            // A privilege without a name is still one the token holds.
            Err(_) => format!("luid:{}:{}", entry.Luid.HighPart, entry.Luid.LowPart),
        };
        privileges.push(crate::Privilege {
            name,
            enabled: entry.Attributes.0 & SE_PRIVILEGE_ENABLED.0 != 0,
        });
    }
    Ok(privileges)
}

/// What `GetTokenInformation` wrote, and how much of it.
///
/// Kept together so that a structure is read out of it only when Windows wrote
/// at least that much. The casts this replaced trusted the buffer to be long
/// enough because the first call had sized it - which holds as long as the call
/// does what it says, and is not checked anywhere.
pub(crate) struct TokenInfo {
    /// In words rather than bytes, so the buffer is aligned for the
    /// structures Windows writes into it. A `Vec<u8>` is aligned to one byte,
    /// and reading a TOKEN_USER out of it would be a misaligned read.
    words: Vec<u64>,
    /// How many bytes of it Windows wrote.
    len: usize,
}

impl TokenInfo {
    /// The start of the buffer read as a `T`, refused unless Windows wrote at
    /// least as many bytes as a `T` has.
    pub(crate) fn view<T>(&self) -> Result<&T, PlatformError> {
        const { assert!(align_of::<T>() <= align_of::<u64>()) };
        if self.len < size_of::<T>() || self.words.len() * size_of::<u64>() < size_of::<T>() {
            return Err(short(std::any::type_name::<T>(), self.len));
        }
        // SAFETY: the buffer holds at least `size_of::<T>()` bytes Windows
        // wrote (checked above), is aligned to eight, which is at least what a
        // `T` needs (checked at compile time), and lives as long as `self`.
        // Every `T` read here is a plain C structure of integers and pointers,
        // for which any bytes Windows wrote are a valid value.
        Ok(unsafe { &*self.words.as_ptr().cast::<T>() })
    }

    /// `count` entries of `E` that start `offset` bytes into the buffer - the
    /// array at the end of a header [`TokenInfo::view`] read - refused unless
    /// Windows wrote all of them.
    ///
    /// Taken from the buffer itself and not from a reference to the header: a
    /// reference to `TOKEN_GROUPS` covers the header with its one declared
    /// entry, and a slice made from it that runs past that is a slice over
    /// memory the reference never had.
    pub(crate) fn entries<E>(&self, offset: usize, count: usize) -> Result<&[E], PlatformError> {
        const { assert!(align_of::<E>() <= align_of::<u64>()) };
        let wanted = count
            .checked_mul(size_of::<E>())
            .and_then(|entries| entries.checked_add(offset));
        if wanted.is_none_or(|wanted| wanted > self.len || wanted > self.words.len() * 8)
            || !offset.is_multiple_of(align_of::<E>())
        {
            return Err(short(std::any::type_name::<E>(), self.len));
        }
        // SAFETY: `offset` is inside the buffer, which holds at least
        // `offset` bytes and the entries after them (checked above).
        let first = unsafe { self.words.as_ptr().cast::<u8>().add(offset) };
        // SAFETY: the `count` entries lie inside what Windows wrote (checked
        // above), start at a multiple of their alignment in a buffer aligned
        // to eight (checked above and at compile time), and are borrowed
        // from `self` for as long as the slice lives. Every `E` read here is
        // a plain C structure of integers and pointers, for which any bytes
        // are a valid value.
        Ok(unsafe { std::slice::from_raw_parts(first.cast::<E>(), count) })
    }
}

/// A token answer shorter than the structure it was read as.
fn short(what: &str, len: usize) -> PlatformError {
    PlatformError::Call {
        call: "GetTokenInformation",
        source: std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{len} bytes are too few for a {what}"),
        ),
    }
}

/// Asks for one piece of token information, sizing the buffer as Windows asks.
pub(crate) fn token_information(
    token: HANDLE,
    class: windows::Win32::Security::TOKEN_INFORMATION_CLASS,
) -> Result<TokenInfo, PlatformError> {
    use windows::Win32::Foundation::{ERROR_BAD_LENGTH, ERROR_INSUFFICIENT_BUFFER};
    use windows::Win32::Security::GetTokenInformation;

    let mut needed = 0u32;
    // The first call is expected to fail, and it is how the length is asked
    // for: "buffer too small" for a class of variable length, "bad length" for
    // one of fixed size such as TokenElevation (seen in the test below). Any
    // other failure is the answer - an access that was denied used to read as
    // "the token holds nothing of that kind". SAFETY: passing no buffer with a
    // length of zero is the documented way to ask, and `needed` is a valid
    // place for the answer.
    let asked = unsafe { GetTokenInformation(token, class, None, 0, &raw mut needed) };
    if let Err(error) = asked
        && error.code() != ERROR_INSUFFICIENT_BUFFER.to_hresult()
        && error.code() != ERROR_BAD_LENGTH.to_hresult()
    {
        return Err(PlatformError::Call {
            call: "GetTokenInformation",
            source: std::io::Error::from(error),
        });
    }
    if needed == 0 {
        return Err(PlatformError::Call {
            call: "GetTokenInformation",
            source: std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "the token holds nothing of that kind",
            ),
        });
    }

    // In words rather than bytes, so the buffer is aligned for the structures
    // Windows writes into it. A `Vec<u8>` is aligned to one byte, and reading
    // a TOKEN_USER out of it would be a misaligned read.
    let words = (needed as usize).div_ceil(size_of::<u64>()).max(1);
    let mut buffer = vec![0u64; words];
    let size = needed;
    // SAFETY: `buffer` is at least `needed` bytes long, which is the length
    // Windows just asked for, and aligned to eight.
    unsafe {
        GetTokenInformation(
            token,
            class,
            Some(buffer.as_mut_ptr().cast()),
            size,
            &raw mut needed,
        )
    }
    .map_err(|error| PlatformError::Call {
        call: "GetTokenInformation",
        source: std::io::Error::from(error),
    })?;

    Ok(TokenInfo {
        words: buffer,
        len: (needed as usize).min(size as usize),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::{TOKEN_ELEVATION, TOKEN_USER};

    /// A structure is read only out of as many bytes as it has.
    #[test]
    fn an_answer_too_short_for_its_structure_is_refused() {
        let short = TokenInfo {
            words: vec![0; 4],
            len: size_of::<TOKEN_USER>() - 1,
        };
        assert!(short.view::<TOKEN_USER>().is_err());

        let enough = TokenInfo {
            words: vec![0; 4],
            len: size_of::<TOKEN_ELEVATION>(),
        };
        assert!(enough.view::<TOKEN_ELEVATION>().is_ok());
    }

    /// The array after a header is read out of the buffer, as far as Windows
    /// wrote it and no further - built here as Windows would build a
    /// TOKEN_GROUPS of two, and readable by Miri, which follows no call.
    #[test]
    fn the_entries_after_a_header_are_read_out_of_the_buffer() {
        // A count, padding, then two entries of two words each.
        let info = TokenInfo {
            words: vec![2, 0x11, 0x22, 0x33, 0x44],
            len: 5 * 8,
        };
        let entries: &[[u64; 2]] = info.entries(8, 2).expect("two entries");
        assert_eq!(entries, [[0x11, 0x22], [0x33, 0x44]]);

        assert!(
            info.entries::<[u64; 2]>(8, 3).is_err(),
            "past what was written"
        );
        assert!(info.entries::<[u64; 2]>(4, 1).is_err(), "misaligned");
        assert!(
            info.entries::<[u64; 2]>(8, usize::MAX).is_err(),
            "overflowing"
        );
    }

    /// The process's own token answers who it is, whether it is elevated and
    /// what it holds - the whole way through, against Windows, with nothing but
    /// a query right. Each class asks for its length differently, and the
    /// fixed-size one is what showed that "bad length" is an answer too.
    #[test]
    fn the_own_token_names_its_account() {
        use windows::Win32::Security::TOKEN_QUERY;
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

        let mut token = HANDLE::default();
        // SAFETY: returns the pseudo handle for this process, which needs no
        // closing; it takes nothing.
        let process = unsafe { GetCurrentProcess() };
        // SAFETY: `token` is a valid place for the result.
        unsafe { OpenProcessToken(process, TOKEN_QUERY, &raw mut token) }
            .expect("the own process token");
        let token = Token::new(token);
        let account = account_of(token.handle());
        let elevated = is_elevated_token(token.handle());
        let privileges = privileges_of(token.handle());
        let sids = sids_of(token.handle());
        drop(token);

        assert!(account.expect("an account").contains('\\'));
        // The account first, then its groups - among them always the
        // well-known "Everyone" (S-1-1-0), enabled in every token there is.
        let sids = sids.expect("its SIDs");
        assert!(
            sids.first().is_some_and(|sid| sid.starts_with("S-1-5-")),
            "{sids:?}"
        );
        assert!(sids.iter().any(|sid| sid == "S-1-1-0"), "{sids:?}");
        assert!(elevated.is_ok(), "{elevated:?}");
        assert_ne!(
            privileges.expect("its privileges"),
            [] as [crate::Privilege; 0]
        );
    }

    /// A length Windows reports past the end of the buffer is held to the
    /// buffer, not taken as an index.
    #[test]
    fn a_reported_length_never_reaches_past_the_buffer() {
        let buffer = [0x50_u16, 0x43, 0];
        assert_eq!(reported(&buffer, 2), &[0x50, 0x43]);
        assert_eq!(reported(&buffer, 0), &[] as &[u16]);
        assert_eq!(reported(&buffer, 400), &buffer);
        assert_eq!(reported(&buffer, u32::MAX), &buffer);
    }
}
