// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A press on a notification in Windows' notification centre, carried to
//! the program (ADR-0245).
//!
//! # Why a COM class
//!
//! A toast waits in the notification centre for days, and a press there may
//! come when no HardwareCockpit runs. Windows reaches a desktop program for such a
//! press only through a COM class of the program's own: the start menu's
//! shortcut names the class beside the program's AppUserModelID
//! (`System.AppUserModel.ToastActivatorCLSID`), the class is registered as a
//! local server - the program's file under `LocalServer32` -, and Windows
//! creates it, starting the program for it where none runs, and calls its
//! `INotificationActivationCallback::Activate` with the toast's `launch`
//! string (Microsoft, "Respond to toast activations"; "Author COM components
//! with C++/WinRT", the example `ToastAndCallback`). The string is null where
//! the toast carried none (`INotificationActivationCallback::Activate`).
//!
//! The installer registers the class and names it on the shortcut
//! (`RegisterActivator` in `crates/hwcockpit-ui/windows/installer.nsi`,
//! `NameShortcut` in `crates/hwcockpit-ui/windows/shortcut.nsh`, both held to
//! [`CLSID_TEXT`] and [`TOAST_ACTIVATED`] by tests in
//! `crates/hwcockpit-ui/src/installer_script.rs`). Nothing here writes to the
//! registry. Whether Windows then really starts the program for a press has
//! not been tried on an installed package yet.
//!
//! # Started for it
//!
//! COM starts a local server with the command line the registry holds and
//! " -Embedding" appended (Microsoft, "LocalServer32"); the installer's line
//! carries [`TOAST_ACTIVATED`] before it. Either says that this start is
//! Windows' for a press ([`started_by_windows`]). Such a process has to
//! register the class object within COM's time - sixty seconds by default,
//! the same page says -, is handed the activation, and decides what to do
//! with what it carried: [`receive`]. What the press asks for, and telling a
//! running instance about it (`crate::instance`), are the caller's.
//!
//! # One activation, and then none
//!
//! The class object is registered for a single use (`REGCLS_SINGLEUSE`, as
//! Microsoft's example registers it) and revoked once the activation has
//! come or the wait is over. A running HardwareCockpit registers none. So every
//! press in the notification centre comes the same way: Windows starts the
//! program, and the process it started either becomes HardwareCockpit or tells the
//! HardwareCockpit that runs and ends.
//!
//! # On a thread of its own
//!
//! In COM's multithreaded apartment, on a thread nothing else uses: Windows
//! calls the class on threads of COM's own, and the program's main thread
//! must stay out of that apartment - the window's event loop initialises OLE
//! apartment-threaded there, for drag and drop, and panics on a thread
//! already in the other model (`winit` 0.30,
//! `platform_impl/windows/window.rs`).

use std::time::Duration;

use crate::PlatformError;

/// The class Windows creates for a press in the notification centre:
/// generated for HardwareCockpit on 2026-11-14, and never to change - the installer
/// writes it into the registry and onto the start menu's shortcut, and an
/// installation of an earlier version is found by it.
#[cfg(windows)]
pub const CLSID: windows::core::GUID =
    windows::core::GUID::from_u128(0x3d93_351d_ef8c_45a1_8386_88ef_776e_5552);

/// [`CLSID`] as the registry and the installer write it
/// (`HWCOCKPIT_TOAST_ACTIVATOR` in `crates/hwcockpit-ui/windows/shortcut.nsh`).
pub const CLSID_TEXT: &str = "{3D93351D-EF8C-45A1-8386-88EF776E5552}";

/// The argument the installer gives the local server in `LocalServer32`, by
/// which the program knows that Windows started it for a press.
pub const TOAST_ACTIVATED: &str = "-ToastActivated";

/// What COM appends to the command line of every local server it starts
/// (Microsoft, "LocalServer32").
pub const EMBEDDING: &str = "-Embedding";

/// Whether these arguments - the program's own name first, as
/// `std::env::args` gives them - are those of a start by Windows for a press
/// in the notification centre.
pub fn started_by_windows(arguments: &[String]) -> bool {
    arguments.iter().skip(1).any(|argument| {
        argument.eq_ignore_ascii_case(TOAST_ACTIVATED) || argument.eq_ignore_ascii_case(EMBEDDING)
    })
}

/// Registers the class for one activation, waits up to `within` for Windows
/// to make it, and hands back what the pressed toast carried - its `launch`,
/// empty where it carried none -, or nothing where no activation came.
///
/// On a thread of its own, in the multithreaded apartment; the class object
/// is revoked before this returns, whatever came.
///
/// # Errors
///
/// [`PlatformError::Call`] when no thread could be started, COM could not be
/// initialised on it or the class object could not be registered;
/// [`PlatformError::Refused`] when that thread ended in a panic.
#[cfg(windows)]
pub fn receive(within: Duration) -> Result<Option<String>, PlatformError> {
    let serving = std::thread::Builder::new()
        .name("hwcockpit-activator".to_owned())
        .spawn(move || serve(within))
        .map_err(|error| PlatformError::Call {
            call: "spawn",
            source: error,
        })?;
    serving.join().unwrap_or_else(|_| {
        Err(PlatformError::Refused {
            path: String::new(),
            reason: "the activator's thread ended in a panic",
        })
    })
}

/// Not available outside Windows (ADR-0002).
///
/// # Errors
///
/// Always [`PlatformError::Refused`].
#[cfg(not(windows))]
pub fn receive(within: Duration) -> Result<Option<String>, PlatformError> {
    let _ = within;
    Err(PlatformError::Refused {
        path: String::new(),
        reason: "no notification centre outside Windows",
    })
}

/// [`receive`]'s thread: COM entered, the class object registered, the
/// activation awaited, the class object revoked and COM left.
#[cfg(windows)]
fn serve(within: Duration) -> Result<Option<String>, PlatformError> {
    use windows::Win32::System::Com::{
        CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoInitializeEx, CoRegisterClassObject,
        CoRevokeClassObject, CoUninitialize, IClassFactory, REGCLS_SINGLEUSE,
    };

    /// COM on this thread until it is dropped, after everything that needed
    /// it.
    struct Com;

    impl Drop for Com {
        fn drop(&mut self) {
            // SAFETY: balances the successful `CoInitializeEx` below, on the
            // same thread, once the class object is revoked and released.
            unsafe { CoUninitialize() };
        }
    }

    // SAFETY: no reserved pointer; a thread of its own, made for this, in no
    // apartment yet.
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
        .ok()
        .map_err(|error| failed("CoInitializeEx", error))?;
    let _com = Com;

    let (sender, heard) = std::sync::mpsc::channel();
    let factory: IClassFactory = class::Factory { sender }.into();
    // SAFETY: the identifier is a constant; the factory is a live COM object,
    // which COM holds a reference to from here until it is revoked below.
    let cookie =
        unsafe { CoRegisterClassObject(&CLSID, &factory, CLSCTX_LOCAL_SERVER, REGCLS_SINGLEUSE) }
            .map_err(|error| failed("CoRegisterClassObject", error))?;
    let said = heard.recv_timeout(within).ok();
    // SAFETY: the cookie is the registration above, revoked once, here.
    if let Err(error) = unsafe { CoRevokeClassObject(cookie) } {
        tracing::warn!(problem = %error, "the activator could not be revoked");
    }
    drop(factory);
    Ok(said)
}

/// The two COM objects Windows is handed: the class factory and the class.
///
/// A module of their own for what `windows`' `implement` macro writes beside
/// them, which pedantic Clippy reads as this crate's: functions marked
/// `#[inline(always)]` and a reference turned into a raw pointer with `as`.
#[cfg(windows)]
#[expect(
    clippy::inline_always,
    clippy::ref_as_ptr,
    reason = "the code windows' implement macro writes for a COM class"
)]
mod class {
    /// The class factory COM asks for an object of the class: one
    /// [`Callback`] per request, each handing what it is told to the thread
    /// that waits.
    #[windows::core::implement(windows::Win32::System::Com::IClassFactory)]
    pub(super) struct Factory {
        /// Where each callback hands what it is told.
        pub(super) sender: std::sync::mpsc::Sender<String>,
    }

    impl windows::Win32::System::Com::IClassFactory_Impl for Factory_Impl {
        fn CreateInstance(
            &self,
            outer: windows::core::Ref<windows::core::IUnknown>,
            iid: *const windows::core::GUID,
            object: *mut *mut core::ffi::c_void,
        ) -> windows::core::Result<()> {
            use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_POINTER};
            use windows::Win32::UI::Notifications::INotificationActivationCallback;
            use windows::core::Interface;

            if object.is_null() || iid.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: COM's out pointer, checked not to be null above; cleared
            // first, as a failure has to leave it.
            unsafe { object.write(core::ptr::null_mut()) };
            if !outer.is_null() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let callback: INotificationActivationCallback = Callback {
                sender: self.sender.clone(),
            }
            .into();
            // SAFETY: the interface identifier and the out pointer are COM's,
            // valid for this call and checked not to be null above.
            unsafe { callback.query(iid, object) }.ok()
        }

        fn LockServer(&self, lock: windows::core::BOOL) -> windows::core::Result<()> {
            // The process lives as long as the program needs it, not as long as
            // COM holds the server: nothing to count.
            let _ = lock;
            Ok(())
        }
    }

    /// The class itself: what `Activate` is handed goes to the waiting thread.
    #[windows::core::implement(windows::Win32::UI::Notifications::INotificationActivationCallback)]
    struct Callback {
        sender: std::sync::mpsc::Sender<String>,
    }

    impl windows::Win32::UI::Notifications::INotificationActivationCallback_Impl for Callback_Impl {
        fn Activate(
            &self,
            app: &windows::core::PCWSTR,
            arguments: &windows::core::PCWSTR,
            data: *const windows::Win32::UI::Notifications::NOTIFICATION_USER_INPUT_DATA,
            count: u32,
        ) -> windows::core::Result<()> {
            // The program's name and a toast's inputs: HardwareCockpit's toasts have
            // none, and only one program's toasts reach this class.
            let _ = (app, data, count);
            let said = if arguments.is_null() {
                String::new()
            } else {
                // SAFETY: not null, and Windows hands a null-terminated wide
                // string that lives for the call
                // (`INotificationActivationCallback::Activate`).
                unsafe { arguments.to_string() }.unwrap_or_default()
            };
            // Nobody may be waiting any more - an activation after the wait -,
            // and that press then asks nothing of this process.
            let _ = self.sender.send(said);
            Ok(())
        }
    }
}

/// A failed call, as the crate reports one.
#[cfg(windows)]
fn failed(call: &'static str, error: windows::core::Error) -> PlatformError {
    PlatformError::Call {
        call,
        source: std::io::Error::from(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(given: &[&str]) -> Vec<String> {
        given
            .iter()
            .map(|argument| (*argument).to_owned())
            .collect()
    }

    /// The installer's argument, COM's, both, in any case - and nothing in
    /// the program's own name or in an ordinary start.
    #[test]
    fn a_start_by_windows_is_known_by_its_arguments() {
        let program = r"C:\Program Files\HardwareCockpit\hwcockpit-ui.exe";
        assert!(started_by_windows(&arguments(&[
            program,
            TOAST_ACTIVATED,
            EMBEDDING
        ])));
        assert!(started_by_windows(&arguments(&[program, "-embedding"])));
        assert!(started_by_windows(&arguments(&[
            program,
            "-toastactivated"
        ])));
        assert!(!started_by_windows(&arguments(&[program])));
        assert!(!started_by_windows(&arguments(&[program, "--minimized"])));
        assert!(!started_by_windows(&arguments(&["-Embedding"])));
    }

    /// The text the installer writes is the class's identifier.
    #[cfg(windows)]
    #[test]
    fn the_text_is_the_class_s_identifier() {
        assert_eq!(CLSID_TEXT, format!("{{{CLSID:?}}}"));
    }

    /// What COM does with the class, without registering it anywhere: the
    /// factory makes the callback, and the callback hands what a pressed
    /// toast carried to whoever waits - its `launch`, and nothing for one
    /// that carried none.
    #[cfg(windows)]
    #[test]
    fn a_press_hands_back_what_the_toast_carried() {
        use windows::Win32::System::Com::IClassFactory;
        use windows::Win32::UI::Notifications::INotificationActivationCallback;
        use windows::core::{IUnknown, PCWSTR, w};

        let (sender, heard) = std::sync::mpsc::channel();
        let factory: IClassFactory = class::Factory { sender }.into();
        // SAFETY: a live factory of this process; no outer object.
        let callback: INotificationActivationCallback =
            unsafe { factory.CreateInstance(None::<&IUnknown>) }.expect("a callback");

        // SAFETY: two null-terminated literals and no inputs.
        unsafe { callback.Activate(w!("hwcockpit.ui"), w!("alarms"), &[]) }.expect("activated");
        assert_eq!(
            heard.recv_timeout(Duration::from_secs(5)).expect("heard"),
            "alarms"
        );
        // SAFETY: a literal, a null pointer Windows may hand, and no inputs.
        unsafe { callback.Activate(w!("hwcockpit.ui"), PCWSTR::null(), &[]) }.expect("activated");
        assert_eq!(
            heard.recv_timeout(Duration::from_secs(5)).expect("heard"),
            ""
        );

        // Asked to be part of another object, it refuses, as a class that
        // cannot be aggregated must.
        let outer: IUnknown = windows::core::Interface::cast(&factory).expect("its IUnknown");
        // SAFETY: a live factory of this process and a live outer object.
        let aggregated: windows::core::Result<INotificationActivationCallback> =
            unsafe { factory.CreateInstance(&outer) };
        assert_eq!(
            aggregated.map(drop).map_err(|error| error.code()),
            Err(windows::Win32::Foundation::CLASS_E_NOAGGREGATION)
        );
    }
}
