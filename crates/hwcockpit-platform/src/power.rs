// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Being told that the machine is about to sleep, and that it has woken.
//!
//! A fan left in manual mode across a suspend is the worst case this project
//! has: the process is frozen, nothing regulates the fan, and it stays
//! wherever the service pinned it until the machine comes back. So the service hands
//! every control back before the machine sleeps and takes them over again
//! after it wakes (F-045).
//!
//! # Only S3 and S4, and that is right
//!
//! **Modern Standby raises nothing here, and needs to raise nothing.** A
//! machine in S0 low power idle never leaves the working state: this service
//! keeps running and keeps regulating, so no fan is left pinned and there is
//! nothing to hand back. Microsoft says as much of `PBT_APMSUSPEND` - a
//! process that goes on running is not told - and the same holds for this
//! registration.
//!
//! Measured on 2026-09-24 rather than assumed: a notebook that offers only
//! S0 low power idle (`powercfg /a`) entered and left Modern Standby twice,
//! Windows logged all four transitions (Kernel-Power 506 and 507), and no
//! callback arrived. The control loop ran through the whole of it - and had
//! work to do, because the processor reached 92 °C **while in standby** with
//! the lid shut and the emergency rule took hold. A build that treated
//! Modern Standby as sleep would have handed the fans back at exactly the
//! moment they were needed.
//!
//! # Why not the service control handler
//!
//! A Windows service can receive `SERVICE_CONTROL_POWEREVENT`.
//! `PowerRegisterSuspendResumeNotification` delivers to a callback instead:
//! it works in any process, needs no window and no message loop, and is what
//! the safety model names (`docs/02-architecture/security-model.md`, 2.2).
//!
//! # The callback runs on the power manager's thread
//!
//! It is not a message that can be handled later. Windows allows an
//! application a short moment - two seconds is the figure Microsoft gives -
//! before it suspends anyway. Whatever has to happen before the machine
//! sleeps has to happen inside the callback, which is why [`PowerHandler`]
//! must be prepared to work there: on another thread, under time pressure,
//! while the rest of the service is still running.

use std::sync::Arc;

use crate::PlatformError;

/// What the power manager reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerEvent {
    /// The machine is about to suspend.
    ///
    /// Everything that must be undone has to be undone now, in this call.
    /// After it returns the machine may stop executing at any moment.
    Suspending,
    /// The machine has woken.
    ///
    /// Devices may have changed while it slept: a USB controller can be gone,
    /// and a chip may have been reinitialised by the firmware.
    Resumed,
}

/// Something that wants to hear about suspend and resume.
///
/// `Send + Sync` because the callback arrives on a thread of the power
/// manager's choosing while the service is running normally on its own.
pub trait PowerHandler: Send + Sync {
    /// Handles one event, on the power manager's thread.
    ///
    /// For [`PowerEvent::Suspending`] this call is the whole window there is.
    /// It should do its work and return quickly; blocking indefinitely delays
    /// the machine going to sleep and will eventually be overridden.
    fn on_power_event(&self, event: PowerEvent);
}

/// An active registration. Dropping it stops the notifications.
#[derive(Debug)]
pub struct PowerWatch {
    /// What the system handed out to unregister with.
    registration: *mut core::ffi::c_void,
    /// The subscription, kept alive for as long as the registration is.
    ///
    /// Windows is documented to copy the callback and context out of this
    /// structure during registration. Keeping it anyway costs two pointers
    /// and removes the question.
    #[cfg(windows)]
    _subscription: Box<windows::Win32::System::Power::DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS>,
}

// SAFETY: what moves with the watch is bound to no thread:
// - the registration handle, an opaque value only ever passed back to
//   `PowerUnregisterSuspendResumeNotification`, which may be called from any
//   thread. It names the registration, not the thread that made it: the
//   callbacks it leads to arrive on the power manager's thread whichever
//   thread registered (see the module comment);
// - the subscription box, owned here and never dereferenced by this crate;
// - the context it points at, a `Box<Arc<dyn PowerHandler>>` leaked on purpose
//   (see `Drop`): the callback reads it on the power manager's thread whoever
//   holds the watch, and `PowerHandler` is `Send + Sync`.
// Not `Sync`, and nothing needs it.
unsafe impl Send for PowerWatch {}

/// Asks the power manager to report suspend and resume.
///
/// The handler is kept alive for the rest of the process, see [`PowerWatch`].
///
/// # Errors
///
/// [`PlatformError::Call`] when the suspend and resume notification cannot be
/// registered. The handler is dropped again.
#[cfg(windows)]
pub fn watch_power(handler: Arc<dyn PowerHandler>) -> Result<PowerWatch, PlatformError> {
    use windows::Win32::Foundation::{ERROR_SUCCESS, HANDLE};
    use windows::Win32::System::Power::{
        DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS, PowerRegisterSuspendResumeNotification,
    };
    use windows::Win32::UI::WindowsAndMessaging::DEVICE_NOTIFY_CALLBACK;

    // A thin pointer the callback can turn back into the handler. `Arc<dyn
    // PowerHandler>` is two words wide and does not fit through a `*mut
    // c_void`, so the box is what travels.
    let context = Box::into_raw(Box::new(handler));

    let mut subscription = Box::new(DEVICE_NOTIFY_SUBSCRIBE_PARAMETERS {
        Callback: Some(on_power_change),
        Context: context.cast(),
    });

    let mut registration: *mut core::ffi::c_void = std::ptr::null_mut();
    // SAFETY: `subscription` is a valid, properly aligned structure that
    // outlives the call, `registration` is a valid writable pointer, and
    // DEVICE_NOTIFY_CALLBACK is the flag that makes the recipient a pointer to
    // that structure rather than a window or service handle.
    let result = unsafe {
        PowerRegisterSuspendResumeNotification(
            DEVICE_NOTIFY_CALLBACK,
            HANDLE((&raw mut *subscription).cast()),
            &raw mut registration,
        )
    };

    if result != ERROR_SUCCESS {
        // SAFETY: registration failed, so nothing holds the context pointer
        // and this is the only owner. It came from `Box::into_raw` above.
        drop(unsafe { Box::from_raw(context) });
        return Err(PlatformError::Call {
            call: "PowerRegisterSuspendResumeNotification",
            source: std::io::Error::from_raw_os_error(i32::try_from(result.0).unwrap_or(i32::MAX)),
        });
    }

    Ok(PowerWatch {
        registration,
        _subscription: subscription,
    })
}

/// Power notifications - not available outside Windows (ADR-0002).
#[cfg(not(windows))]
pub fn watch_power(handler: Arc<dyn PowerHandler>) -> Result<PowerWatch, PlatformError> {
    let _ = handler;
    Ok(PowerWatch {
        registration: std::ptr::null_mut(),
    })
}

#[cfg(windows)]
impl Drop for PowerWatch {
    fn drop(&mut self) {
        use windows::Win32::System::Power::{
            HPOWERNOTIFY, PowerUnregisterSuspendResumeNotification,
        };

        if self.registration.is_null() {
            return;
        }
        // SAFETY: the handle came from a successful registration and is passed
        // back exactly once, from `Drop`.
        let _ = unsafe {
            PowerUnregisterSuspendResumeNotification(HPOWERNOTIFY(self.registration as isize))
        };

        // The context is deliberately not freed. Whether a callback can still
        // be in flight at this moment is not documented, and one leaked
        // pointer-sized allocation per process is a better trade than a
        // use-after-free inside the power manager. A service registers once.
    }
}

/// What Windows calls when the machine suspends or resumes.
///
/// Translates the two events this project acts on and ignores the rest.
#[cfg(windows)]
unsafe extern "system" fn on_power_change(
    context: *const core::ffi::c_void,
    event_type: u32,
    _setting: *const core::ffi::c_void,
) -> u32 {
    use windows::Win32::UI::WindowsAndMessaging::{
        PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
    };

    let event = match event_type {
        PBT_APMSUSPEND => PowerEvent::Suspending,
        // Both arrive on a normal wake: the automatic one on every resume, the
        // other only when a person woke the machine. The handler is expected
        // to cope with hearing it twice rather than this guessing which came
        // first.
        PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => PowerEvent::Resumed,
        _ => return 0,
    };

    if context.is_null() {
        return 0;
    }
    // SAFETY: the pointer is the one handed to the registration in
    // `watch_power` and is never freed while a registration exists, so it
    // still points at a live `Arc<dyn PowerHandler>`. Only a shared reference
    // is taken, and `PowerHandler` is `Sync`.
    let handler = unsafe { &*context.cast::<Arc<dyn PowerHandler>>() };
    // A panic must not reach the power manager's frame: Rust ends the process
    // there, and the handler on the way to sleep is the one place that hands
    // the hardware back before the machine stops (ADR-0089, which changes
    // ADR-0052 for this callback). Caught, the panic hook has already run, and
    // what the handler does about the rest is its own business.
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handler.on_power_event(event);
    }));
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Records what it was told.
    struct Recorder(Mutex<Vec<PowerEvent>>);

    impl PowerHandler for Recorder {
        fn on_power_event(&self, event: PowerEvent) {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(event);
        }
    }

    #[test]
    #[cfg(windows)]
    fn the_events_this_project_acts_on_are_translated() {
        use windows::Win32::UI::WindowsAndMessaging::{
            PBT_APMPOWERSTATUSCHANGE, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND, PBT_APMSUSPEND,
        };

        // The callback on its own, without the registration around it: the
        // part that can be checked without suspending the machine the test
        // runs on. What cannot be checked here is whether Windows ever calls
        // it - that needs a real machine going to sleep.
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let handler: Arc<dyn PowerHandler> = Arc::clone(&recorder) as Arc<dyn PowerHandler>;
        let context = Box::into_raw(Box::new(handler));

        for event in [
            PBT_APMSUSPEND,
            PBT_APMRESUMEAUTOMATIC,
            PBT_APMRESUMESUSPEND,
            // Nothing to do with sleeping: the machine moved to battery.
            PBT_APMPOWERSTATUSCHANGE,
        ] {
            // SAFETY: `context` is the box created just above and still owned
            // here; the setting pointer is unused for these event types.
            let answer = unsafe { on_power_change(context.cast(), event, std::ptr::null()) };
            assert_eq!(answer, 0, "the callback always reports success");
        }

        // SAFETY: the loop is done and nothing else holds the pointer.
        drop(unsafe { Box::from_raw(context) });

        let seen = recorder
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        assert_eq!(
            seen,
            vec![
                PowerEvent::Suspending,
                PowerEvent::Resumed,
                PowerEvent::Resumed
            ],
            "the battery event is not one the service handles"
        );
    }

    #[test]
    #[cfg(windows)]
    fn the_registration_is_accepted_by_windows() {
        // Registering does not suspend anything, so this can run anywhere. It
        // covers the half of the call that the callback test cannot: that the
        // flags, the recipient pointer and the handle are marshalled the way
        // the power manager expects. A wrong recipient comes back as
        // ERROR_INVALID_PARAMETER rather than being ignored.
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let watch = watch_power(recorder as Arc<dyn PowerHandler>).expect("registration");
        drop(watch);
    }

    /// A handler that panics on the way to sleep (ADR-0089).
    struct Panicking;

    impl PowerHandler for Panicking {
        fn on_power_event(&self, _event: PowerEvent) {
            panic!("a fault in the handler, on purpose");
        }
    }

    /// Before ADR-0089 this test could not exist: the panic would have run
    /// into the callback's `extern "system"` frame, and Rust ends the process
    /// there - this test binary with it.
    #[test]
    #[cfg(windows)]
    fn a_panicking_handler_does_not_take_the_process_with_it() {
        let handler: Arc<dyn PowerHandler> = Arc::new(Panicking);
        let context = Box::into_raw(Box::new(handler));

        // SAFETY: `context` is the box created just above and still owned
        // here; the setting pointer is unused for this event type.
        let answer = unsafe {
            on_power_change(
                context.cast(),
                windows::Win32::UI::WindowsAndMessaging::PBT_APMSUSPEND,
                std::ptr::null(),
            )
        };

        // SAFETY: the call is done and nothing else holds the pointer.
        drop(unsafe { Box::from_raw(context) });
        assert_eq!(answer, 0, "still the answer Windows expects");
    }

    #[test]
    #[cfg(windows)]
    fn a_null_context_is_survived() {
        // Defensive rather than expected: the callback runs on someone else's
        // thread, and a panic there would cross an FFI boundary.
        // SAFETY: a null context is exactly what this checks; the function
        // must not dereference it.
        let answer = unsafe {
            on_power_change(
                std::ptr::null(),
                windows::Win32::UI::WindowsAndMessaging::PBT_APMSUSPEND,
                std::ptr::null(),
            )
        };
        assert_eq!(answer, 0);
    }
}
