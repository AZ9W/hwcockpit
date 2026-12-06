// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The power plan and the power mode Windows runs under (ADR-0210).
//!
//! Two things Windows calls by one word. The **plan** is the scheme chosen in
//! the control panel - "Ausbalanciert", "Höchstleistung" -, a set of settings
//! with a name. The **mode** is the slider of the settings app on top of it -
//! best power efficiency, balanced, best performance - and what Windows makes
//! of it with the battery saver and the game mode: the effective power mode.
//! Either changes how far the processor clocks up, and so how warm it gets.
//!
//! Both are followed rather than asked each pass: the plan through the power
//! setting notification for the active scheme, the mode through the effective
//! power mode's own registration, which also says the mode at once when it is
//! made. Like the suspend notification in [`crate::power`], both arrive on the
//! power manager's threads, through a [`PlanHandler`].

use std::sync::Arc;

use crate::PlatformError;

/// The effective power mode (Windows 10 1809 and later).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// The battery saver is on.
    BatterySaver,
    /// Best power efficiency.
    BetterBattery,
    /// Balanced.
    Balanced,
    /// Better performance.
    HighPerformance,
    /// Best performance.
    MaxPerformance,
    /// The game mode holds.
    GameMode,
    /// Windows Mixed Reality holds.
    MixedReality,
    /// A mode a later Windows added, by its number.
    Other(i32),
}

impl Mode {
    /// The mode as Windows numbers it (`EFFECTIVE_POWER_MODE`).
    pub fn of(number: i32) -> Self {
        match number {
            0 => Self::BatterySaver,
            1 => Self::BetterBattery,
            2 => Self::Balanced,
            3 => Self::HighPerformance,
            4 => Self::MaxPerformance,
            5 => Self::GameMode,
            6 => Self::MixedReality,
            other => Self::Other(other),
        }
    }

    /// The mode's code, as the protocol carries it.
    pub fn code(self) -> &'static str {
        match self {
            Self::BatterySaver => "battery_saver",
            Self::BetterBattery => "better_battery",
            Self::Balanced => "balanced",
            Self::HighPerformance => "high_performance",
            Self::MaxPerformance => "max_performance",
            Self::GameMode => "game_mode",
            Self::MixedReality => "mixed_reality",
            Self::Other(_) => "other",
        }
    }
}

/// The active power plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Its identifier, the scheme's GUID: `381B4222-F694-41F0-9685-FF5BB260DF2E`
    /// is "Ausbalanciert" on every Windows.
    pub id: String,
    /// Its name as Windows shows it, in the language Windows is set to.
    pub name: Option<String>,
}

/// What hears a change of the plan or the mode.
///
/// Called on the power manager's threads, so it must be quick and must not
/// panic: what it does is note the change for whoever asks next.
pub trait PlanHandler: Send + Sync {
    /// The active plan changed; [`active_plan`] says which it is now.
    fn plan_changed(&self);
    /// The effective power mode is `mode` - at once when the watch is made,
    /// and on every change after.
    fn mode_is(&self, mode: Mode);
}

/// The active power plan, asked now.
#[cfg(windows)]
pub fn active_plan() -> Option<Plan> {
    use windows::Win32::Foundation::{ERROR_SUCCESS, HLOCAL, LocalFree};
    use windows::Win32::System::Power::{PowerGetActiveScheme, PowerReadFriendlyName};
    use windows::core::GUID;

    let mut lent: *mut GUID = std::ptr::null_mut();
    // SAFETY: the out parameter is this function's and lives across the call;
    // on success it points at a GUID the system allocated with `LocalAlloc`,
    // which is copied and freed below.
    let asked = unsafe { PowerGetActiveScheme(None, &raw mut lent) };
    if asked != ERROR_SUCCESS || lent.is_null() {
        return None;
    }
    // SAFETY: the call succeeded, so the pointer is valid and aligned.
    let scheme = unsafe { *lent };
    // SAFETY: the memory came from the system's `LocalAlloc` and is freed
    // exactly once, here; nothing refers to it after the copy above.
    let _ = unsafe { LocalFree(Some(HLOCAL(lent.cast()))) };

    let mut size = 0u32;
    // SAFETY: the GUID is this function's; no buffer is passed, so the call
    // only says how large one must be.
    let sized = unsafe {
        PowerReadFriendlyName(
            None,
            Some(&raw const scheme),
            None,
            None,
            None,
            &raw mut size,
        )
    };
    let name = if sized == ERROR_SUCCESS && size > 0 {
        let mut buffer = vec![0u8; usize::try_from(size).unwrap_or(0)];
        // SAFETY: as above, and the buffer holds `size` bytes, which the call
        // writes no more than; it is this function's for the whole call.
        let read = unsafe {
            PowerReadFriendlyName(
                None,
                Some(&raw const scheme),
                None,
                None,
                Some(buffer.as_mut_ptr()),
                &raw mut size,
            )
        };
        (read == ERROR_SUCCESS).then(|| utf16_le(&buffer)).flatten()
    } else {
        None
    };
    Some(Plan {
        id: format!("{scheme:?}"),
        name,
    })
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn active_plan() -> Option<Plan> {
    None
}

/// A null-terminated UTF-16 string in little-endian bytes, as the power
/// manager writes names.
fn utf16_le(bytes: &[u8]) -> Option<String> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&pair| u16::from_le_bytes(pair))
        .take_while(|&unit| unit != 0)
        .collect();
    let name = String::from_utf16(&units).ok()?;
    (!name.is_empty()).then_some(name)
}

/// The registrations for the plan and the mode, given back when dropped.
#[derive(Debug)]
pub struct PlanWatch {
    /// The plan's, to unregister with.
    plan: *mut core::ffi::c_void,
    /// The mode's; null where the registration was refused.
    mode: *mut core::ffi::c_void,
    /// The subscription of the plan's, kept alive with it as
    /// [`crate::power::PowerWatch`] keeps its own.
    #[cfg(windows)]
    _subscription: Box<windows::Win32::System::Power::DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS>,
}

impl PlanWatch {
    /// Whether Windows reports the effective power mode to this process.
    ///
    /// It reports it per session, and whether a service in session 0 is told
    /// is not documented (ADR-0210); a watch whose mode is not reported still
    /// follows the plan.
    pub fn follows_the_mode(&self) -> bool {
        !self.mode.is_null()
    }
}

// SAFETY: what moves with the watch is bound to no thread, as with
// `crate::power::PowerWatch`:
// - the two handles, opaque values only ever passed back to their
//   unregistering calls, which may be made from any thread; they name the
//   registrations, whose callbacks arrive on the power manager's threads
//   whichever thread registered;
// - the subscription box, owned here and never dereferenced by this crate;
// - the context both registrations point at, a `Box<Arc<dyn PlanHandler>>`
//   leaked on purpose (see `Drop`): the callbacks read it whoever holds the
//   watch, and `PlanHandler` is `Send + Sync`. Not `Sync`, and nothing needs it
//   (this used to pass over the leaked context).
unsafe impl Send for PlanWatch {}

/// Asks the power manager to report a change of the plan and the mode.
///
/// The handler is kept alive for the rest of the process, as the suspend
/// watch keeps its own. A mode that cannot be followed is no error: the plan
/// is followed all the same, and [`PlanWatch::follows_the_mode`] says so.
///
/// # Errors
///
/// [`PlatformError::Call`] when the plan's notification cannot be registered.
#[cfg(windows)]
pub fn watch_plan(handler: Arc<dyn PlanHandler>) -> Result<PlanWatch, PlatformError> {
    use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
    use windows::Win32::System::Power::{
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, EFFECTIVE_POWER_MODE_V2,
        PowerRegisterForEffectivePowerModeNotifications, PowerSettingRegisterNotification,
    };
    use windows::Win32::System::SystemServices::GUID_ACTIVE_POWERSCHEME;
    use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

    // A thin pointer both callbacks turn back into the handler, as in
    // `crate::power::watch_power`.
    let context = Box::into_raw(Box::new(handler));
    let mut subscription = Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(on_plan_change),
        Context: context.cast(),
    });

    // A place of its own: a constant has none to take the address of.
    let setting = GUID_ACTIVE_POWERSCHEME;
    let mut plan: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: the GUID is this function's, `subscription` is a valid structure
    // that outlives the call, `plan` is a valid writable pointer, and
    // DEVICE_NOTIFY_CALLBACK makes the recipient a pointer to that structure.
    let registered = unsafe {
        PowerSettingRegisterNotification(
            &raw const setting,
            DEVICE_NOTIFY_CALLBACK,
            HANDLE((&raw mut *subscription).cast()),
            &raw mut plan,
        )
    };
    if registered != ERROR_SUCCESS {
        // SAFETY: nothing was registered, so nothing holds the context and
        // this is its only owner. It came from `Box::into_raw` above.
        drop(unsafe { Box::from_raw(context) });
        return Err(PlatformError::Call {
            call: "PowerSettingRegisterNotification",
            source: std::io::Error::from_raw_os_error(
                i32::try_from(registered.0).unwrap_or(i32::MAX),
            ),
        });
    }

    let mut mode: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: the callback is a function of this module, the context is the
    // live pointer above - never freed while a registration exists - and
    // `mode` is a valid writable pointer.
    let followed = unsafe {
        PowerRegisterForEffectivePowerModeNotifications(
            EFFECTIVE_POWER_MODE_V2,
            Some(on_mode),
            Some(context.cast_const().cast()),
            &raw mut mode,
        )
    };
    if followed.is_err() {
        mode = std::ptr::null_mut();
    }

    Ok(PlanWatch {
        plan,
        mode,
        _subscription: subscription,
    })
}

/// Not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn watch_plan(handler: Arc<dyn PlanHandler>) -> Result<PlanWatch, PlatformError> {
    let _ = handler;
    Ok(PlanWatch {
        plan: std::ptr::null_mut(),
        mode: std::ptr::null_mut(),
    })
}

/// What Windows calls when a power setting this watch asked about changes.
#[cfg(windows)]
unsafe extern "system" fn on_plan_change(
    context: *const core::ffi::c_void,
    event_type: u32,
    _setting: *const core::ffi::c_void,
) -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::PBT_POWERSETTINGCHANGE;

    if event_type != PBT_POWERSETTINGCHANGE || context.is_null() {
        return 0;
    }
    // SAFETY: the pointer is the one handed to the registration in
    // `watch_plan` and is never freed while a registration exists, so it
    // still points at a live `Arc<dyn PlanHandler>`. Only a shared reference
    // is taken, and `PlanHandler` is `Sync`.
    let handler = unsafe { &*context.cast::<Arc<dyn PlanHandler>>() };
    // A panic must not reach the power manager's frame (ADR-0089).
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| handler.plan_changed()));
    0
}

/// What Windows calls with the effective power mode.
#[cfg(windows)]
unsafe extern "system" fn on_mode(
    mode: windows::Win32::System::Power::EFFECTIVE_POWER_MODE,
    context: *const core::ffi::c_void,
) {
    if context.is_null() {
        return;
    }
    // SAFETY: as in `on_plan_change`: the registration's own context.
    let handler = unsafe { &*context.cast::<Arc<dyn PlanHandler>>() };
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handler.mode_is(Mode::of(mode.0));
    }));
}

#[cfg(windows)]
impl Drop for PlanWatch {
    fn drop(&mut self) {
        use windows::Win32::System::Power::{
            HPOWERNOTIFY, PowerSettingUnregisterNotification,
            PowerUnregisterFromEffectivePowerModeNotifications,
        };

        if !self.plan.is_null() {
            // SAFETY: the handle came from a successful registration and is
            // passed back exactly once, from `Drop`.
            let _ = unsafe { PowerSettingUnregisterNotification(HPOWERNOTIFY(self.plan as isize)) };
        }
        if !self.mode.is_null() {
            // SAFETY: as above, for the mode's registration.
            let _ = unsafe { PowerUnregisterFromEffectivePowerModeNotifications(self.mode) };
        }
        // The context is not freed, for the reason `PowerWatch` gives: one
        // leaked pointer is a better trade than a callback in flight on freed
        // memory. A service watches once.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The modes as Windows numbers them, and one a later Windows may add.
    #[test]
    fn a_mode_is_known_by_its_number() {
        assert_eq!(Mode::of(2), Mode::Balanced);
        assert_eq!(Mode::of(4).code(), "max_performance");
        assert_eq!(Mode::of(0).code(), "battery_saver");
        assert_eq!(Mode::of(9), Mode::Other(9));
        assert_eq!(Mode::of(9).code(), "other");
    }

    /// The power manager's names are UTF-16 in little-endian bytes, ended by
    /// a nought.
    #[test]
    fn a_name_is_read_up_to_its_end() {
        let bytes: Vec<u8> = "Höchstleistung"
            .encode_utf16()
            .chain([0, 0x41])
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(utf16_le(&bytes).as_deref(), Some("Höchstleistung"));
        assert_eq!(utf16_le(&[0, 0]), None, "an empty name is none");
    }

    /// The machine this runs on has a plan, and names it - read only.
    #[cfg(windows)]
    #[test]
    fn the_machine_has_a_plan() {
        let plan = active_plan().expect("an active plan");
        assert_eq!(plan.id.len(), 36, "{plan:?}");
    }
}
