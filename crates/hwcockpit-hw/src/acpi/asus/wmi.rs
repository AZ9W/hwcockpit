// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The WMI client of the ATK device's status query (ADR-0185).
//!
//! COM on the calling thread, a connection to `ROOT\WMI` on the local
//! machine - no server named, so no network (AGENTS.md, rule 7) - the class
//! and its status query's input signature, and the instance that belongs to
//! the ATK device. Then one call, [`Atk::status`], which evaluates the
//! status query for a [`Device`] and nothing else.
//!
//! # Time
//!
//! Each status query is semi-synchronous: `ExecMethod` with
//! `WBEM_FLAG_RETURN_IMMEDIATELY` hands back a call result at once, and its
//! answer is awaited for at most the caller's timeout
//! (`IWbemCallResult::GetResultObject`). A timeout does not cancel the
//! evaluation, which the firmware serialises behind every other caller's;
//! so the call result is kept, and no second query is sent until it has
//! answered ([`AtkError::Busy`]) - HardwareCockpit never queues behind itself.
//! Stopping after repeated timeouts is the caller's (ADR-0185).
//!
//! # Security
//!
//! The process's COM security is left as it is - a service shares its
//! process. Only the proxies this client holds are set to impersonate,
//! which WMI asks of a method call (`CoSetProxyBlanket`).

use std::marker::PhantomData;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{E_ACCESSDENIED, RPC_E_CHANGED_MODE};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
    CoSetProxyBlanket, CoUninitialize, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::{VARIANT, VARIANT_0_0, VT_BSTR, VT_I4, VT_UI4, VariantClear};
use windows::Win32::System::Wmi::{
    IEnumWbemClassObject, IWbemCallResult, IWbemClassObject, IWbemLocator, IWbemServices,
    WBEM_E_ACCESS_DENIED, WBEM_E_INVALID_CLASS, WBEM_E_NOT_FOUND, WBEM_FLAG_CONNECT_USE_MAX_WAIT,
    WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_FLAG_RETURN_WBEM_COMPLETE,
    WBEM_S_TIMEDOUT, WbemLocator,
};
use windows::core::{BSTR, HRESULT, IUnknown, Interface, PCWSTR};

use super::{AtkError, CLASS, Device, INPUT, METHOD, NAMESPACE, OUTPUT, is_atk_instance};

/// The most instances of the class looked at for the ATK device's.
const MOST_INSTANCES: usize = 16;

/// COM on this thread, for as long as the client lives.
///
/// Multithreaded, as for a worker thread without a message loop. A thread
/// that already has COM in the other model answers `RPC_E_CHANGED_MODE`,
/// is left as it was, and the client goes ahead with what that thread has;
/// only a successful initialisation is undone. Not `Send`: COM is undone on
/// the thread that initialised it.
struct Com {
    initialised: bool,
    _thread: PhantomData<*const ()>,
}

impl Com {
    fn enter() -> Result<Self, AtkError> {
        // SAFETY: no reserved pointer; the model is a documented constant.
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_ok() {
            Ok(Self {
                initialised: true,
                _thread: PhantomData,
            })
        } else if result == RPC_E_CHANGED_MODE {
            Ok(Self {
                initialised: false,
                _thread: PhantomData,
            })
        } else {
            Err(AtkError::Com {
                call: "CoInitializeEx",
                code: result.0,
            })
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.initialised {
            // SAFETY: balances the successful `CoInitializeEx` of `enter`,
            // on the same thread (the type is not `Send`), after every
            // interface of the client has been released - `Atk` declares
            // this field last.
            unsafe { CoUninitialize() };
        }
    }
}

/// A VARIANT, cleared when dropped.
struct Variant(VARIANT);

impl Variant {
    fn empty() -> Self {
        Self(VARIANT::default())
    }

    /// A `uint32` as WMI takes it: `VT_I4`, the same 32 bits.
    fn of_u32(value: u32) -> Self {
        let mut variant = VARIANT::default();
        // SAFETY: the tagged member of the outer union, taken by reference
        // to write it; a zeroed VARIANT holds nothing that owns memory.
        let inner = unsafe { &mut variant.Anonymous.Anonymous };
        inner.vt = VT_I4;
        inner.Anonymous.lVal = i32::from_ne_bytes(value.to_ne_bytes());
        Self(variant)
    }

    /// The tagged member of the VARIANT: its type and its value.
    fn inner(&self) -> &VARIANT_0_0 {
        // SAFETY: every VARIANT this holds is a zeroed one or one WMI or
        // `of_u32` filled, and in each the outer union holds the tagged
        // member.
        unsafe { &self.0.Anonymous.Anonymous }
    }

    /// The value of a `VT_I4` or `VT_UI4`, as the 32 bits it holds.
    fn as_u32(&self) -> Option<u32> {
        let inner = self.inner();
        if inner.vt == VT_I4 {
            // SAFETY: the member read is the one the type tag names.
            let value = unsafe { inner.Anonymous.lVal };
            Some(u32::from_ne_bytes(value.to_ne_bytes()))
        } else if inner.vt == VT_UI4 {
            // SAFETY: the member read is the one the type tag names.
            Some(unsafe { inner.Anonymous.ulVal })
        } else {
            None
        }
    }

    /// The value of a `VT_BSTR`.
    fn as_string(&self) -> Option<String> {
        let inner = self.inner();
        // SAFETY: the member read is the one the type tag names, and the
        // string is only borrowed.
        (inner.vt == VT_BSTR).then(|| unsafe { &inner.Anonymous.bstrVal }.to_string())
    }
}

impl Drop for Variant {
    fn drop(&mut self) {
        // SAFETY: the VARIANT was initialised (zeroed or filled by WMI or
        // `of_u32`), and clearing it releases what it owns, once.
        let _ = unsafe { VariantClear(&raw mut self.0) };
    }
}

/// A null-terminated wide string, for the names WMI takes as `PCWSTR`.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// An error of a COM or WMI call, by what was called.
fn failed(call: &'static str) -> impl Fn(windows::core::Error) -> AtkError {
    move |error| {
        let code = error.code();
        if code == HRESULT(WBEM_E_ACCESS_DENIED.0) || code == E_ACCESSDENIED {
            AtkError::AccessDenied
        } else {
            AtkError::Com { call, code: code.0 }
        }
    }
}

/// Sets a proxy to identify the caller and let WMI impersonate it.
fn impersonate(proxy: &IUnknown) -> windows::core::Result<()> {
    // SAFETY: `proxy` is a live interface; no server principal, no
    // authentication identity - the process's own - and documented constants.
    unsafe {
        CoSetProxyBlanket(
            proxy,
            RPC_C_AUTHN_WINNT,
            RPC_C_AUTHZ_NONE,
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
    }
}

/// The ATK device's status query, and nothing else (ADR-0185).
///
/// Lives on the thread that opened it: COM is initialised there and undone
/// there when it is dropped.
pub struct Atk {
    services: IWbemServices,
    /// The status query's input signature, from the class.
    input: IWbemClassObject,
    /// The ATK instance's relative path.
    path: BSTR,
    /// Its instance name.
    instance: String,
    /// A status query that has not answered within its timeout.
    pending: Option<IWbemCallResult>,
    /// Last, so that the interfaces above are released before COM is undone.
    _com: Com,
}

impl std::fmt::Debug for Atk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Atk")
            .field("instance", &self.instance)
            .field("pending", &self.pending.is_some())
            .finish_non_exhaustive()
    }
}

impl Atk {
    /// Connects to `ROOT\WMI`, finds the class, its status query and the ATK
    /// device's instance. Calls no method of the class: the class is
    /// described and its instances' names are listed.
    ///
    /// `timeout` bounds each wait for the list of instances.
    ///
    /// # Errors
    ///
    /// [`AtkError::NoClass`] on a machine without the interface,
    /// [`AtkError::AccessDenied`] in a process that is not elevated,
    /// [`AtkError::NoAtkInstance`] where the class belongs to another
    /// device, [`AtkError::Com`] where COM or WMI fail.
    pub fn open(timeout: Duration) -> Result<Self, AtkError> {
        let com = Com::enter()?;

        // SAFETY: the locator's documented class identifier, created in
        // process on a thread with COM.
        let locator: IWbemLocator =
            unsafe { CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) }
                .map_err(failed("CoCreateInstance(WbemLocator)"))?;
        // SAFETY: a local namespace - no server, user, password or
        // authority - and no context.
        let services = unsafe {
            locator.ConnectServer(
                &BSTR::from(NAMESPACE),
                &BSTR::new(),
                &BSTR::new(),
                &BSTR::new(),
                WBEM_FLAG_CONNECT_USE_MAX_WAIT.0,
                &BSTR::new(),
                None,
            )
        }
        .map_err(failed("IWbemLocator::ConnectServer"))?;
        impersonate((&services).into()).map_err(failed("CoSetProxyBlanket"))?;

        let mut class: Option<IWbemClassObject> = None;
        // SAFETY: `class` outlives the call, which writes one reference
        // into it; no call result is asked for.
        unsafe {
            services.GetObject(
                &BSTR::from(CLASS),
                WBEM_FLAG_RETURN_WBEM_COMPLETE,
                None,
                Some(&raw mut class),
                None,
            )
        }
        .map_err(|error| {
            let code = error.code();
            if code == HRESULT(WBEM_E_NOT_FOUND.0) || code == HRESULT(WBEM_E_INVALID_CLASS.0) {
                AtkError::NoClass
            } else {
                failed("IWbemServices::GetObject")(error)
            }
        })?;
        let class = class.ok_or(AtkError::NoClass)?;

        let method = wide(METHOD);
        let mut input: Option<IWbemClassObject> = None;
        let mut output: Option<IWbemClassObject> = None;
        // SAFETY: `method` is a null-terminated wide string that lives
        // until the call has returned; the two signatures outlive it.
        unsafe { class.GetMethod(PCWSTR(method.as_ptr()), 0, &raw mut input, &raw mut output) }
            .map_err(|error| {
                if error.code() == HRESULT(WBEM_E_NOT_FOUND.0) {
                    AtkError::NoStatusQuery
                } else {
                    failed("IWbemClassObject::GetMethod")(error)
                }
            })?;
        let input = input.ok_or(AtkError::NoStatusQuery)?;

        let (path, instance) = atk_instance(&services, timeout)?;
        Ok(Self {
            services,
            input,
            path,
            instance,
            pending: None,
            _com: com,
        })
    }

    /// The ATK device's instance name, for the reports:
    /// `ACPI\PNP0C14\ATK_0`.
    #[must_use]
    pub fn instance(&self) -> &str {
        &self.instance
    }

    /// The status query for `device`: [`super::METHOD`] with its ID, the
    /// raw 32-bit answer; decode it with [`super::fan`] or [`super::mode`].
    ///
    /// Waits at most `timeout` for the answer.
    ///
    /// # Errors
    ///
    /// [`AtkError::TimedOut`] where no answer came in time - the query is
    /// kept, and until it has answered every further call is
    /// [`AtkError::Busy`]; [`AtkError::NoStatus`] where the answer holds no
    /// status; [`AtkError::AccessDenied`] or [`AtkError::Com`] where WMI
    /// refuses or fails.
    pub fn status(&mut self, device: Device, timeout: Duration) -> Result<u32, AtkError> {
        self.settle()?;
        let call = device.call();

        // SAFETY: the input signature is a live class object.
        let parameters = unsafe { self.input.SpawnInstance(0) }
            .map_err(failed("IWbemClassObject::SpawnInstance"))?;
        let name = wide(INPUT);
        let id = Variant::of_u32(call.device_id());
        // SAFETY: `name` is a null-terminated wide string and `id` a VARIANT,
        // both alive until the call has returned; the type is the property's
        // own (0).
        unsafe { parameters.Put(PCWSTR(name.as_ptr()), 0, &raw const id.0, 0) }
            .map_err(failed("IWbemClassObject::Put"))?;

        let mut result: Option<IWbemCallResult> = None;
        // SAFETY: the path and the method's name are BSTRs that live until
        // the call has returned; semi-synchronous, so no output parameters
        // are asked for and the call result is written into `result`.
        unsafe {
            self.services.ExecMethod(
                &self.path,
                &BSTR::from(call.method()),
                WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
                &parameters,
                None,
                Some(&raw mut result),
            )
        }
        .map_err(failed("IWbemServices::ExecMethod"))?;
        let result = result.ok_or(AtkError::NoStatus)?;
        // The call result may be a proxy of its own; where it is not, there
        // is nothing to set.
        let _ = impersonate((&result).into());

        let started = Instant::now();
        let mut raw: *mut core::ffi::c_void = core::ptr::null_mut();
        // SAFETY: the call result is a live interface; `raw` outlives the
        // call, which writes one reference into it on success. Called
        // through the table rather than the wrapper so that the timeout -
        // a success code - can be told from an answer.
        let code = unsafe {
            (Interface::vtable(&result).GetResultObject)(
                Interface::as_raw(&result),
                super::timeout_millis(timeout),
                &raw mut raw,
            )
        };
        if code == HRESULT(WBEM_S_TIMEDOUT.0) {
            self.pending = Some(result);
            return Err(AtkError::TimedOut {
                call: call.method(),
                waited_ms: started.elapsed().as_millis(),
            });
        }
        code.ok()
            .map_err(failed("IWbemCallResult::GetResultObject"))?;
        if raw.is_null() {
            return Err(AtkError::NoStatus);
        }
        // SAFETY: a successful call handed over one reference, not null,
        // which this takes ownership of.
        let answer = unsafe { IWbemClassObject::from_raw(raw) };

        let name = wide(OUTPUT);
        let mut status = Variant::empty();
        #[expect(
            clippy::map_err_ignore,
            reason = "an answer whose status cannot be got is an answer without a status, which `NoStatus` names"
        )]
        // SAFETY: `name` is a null-terminated wide string and `status` an
        // empty VARIANT, both alive until the call has returned.
        unsafe { answer.Get(PCWSTR(name.as_ptr()), 0, &raw mut status.0, None, None) }
            .map_err(|_| AtkError::NoStatus)?;
        status.as_u32().ok_or(AtkError::NoStatus)
    }

    /// Lets go of a query that timed out once it has answered; while it has
    /// not, [`AtkError::Busy`].
    fn settle(&mut self) -> Result<(), AtkError> {
        if let Some(pending) = &self.pending {
            let mut status = 0i32;
            // SAFETY: the call result is a live interface; `status` outlives
            // the call. A timeout of nought only looks.
            let code = unsafe {
                (Interface::vtable(pending).GetCallStatus)(
                    Interface::as_raw(pending),
                    0,
                    &raw mut status,
                )
            };
            if code == HRESULT(WBEM_S_TIMEDOUT.0) {
                return Err(AtkError::Busy);
            }
            self.pending = None;
        }
        Ok(())
    }
}

/// The relative path and name of the class's instance that belongs to the
/// ATK device. Lists the instances' names; evaluates no method.
fn atk_instance(services: &IWbemServices, timeout: Duration) -> Result<(BSTR, String), AtkError> {
    let query = format!("SELECT InstanceName FROM {CLASS}");
    // SAFETY: two BSTRs that live until the call has returned, no context.
    let instances: IEnumWbemClassObject = unsafe {
        services.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from(query.as_str()),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        )
    }
    .map_err(failed("IWbemServices::ExecQuery"))?;
    let _ = impersonate((&instances).into());

    let instance_name = wide("InstanceName");
    let relative_path = wide("__RELPATH");
    let mut found = Vec::new();
    while found.len() < MOST_INSTANCES {
        let mut next: [Option<IWbemClassObject>; 1] = [None];
        let mut returned = 0u32;
        // SAFETY: room for one object, and `returned` outlives the call.
        let code =
            unsafe { instances.Next(super::timeout_millis(timeout), &mut next, &raw mut returned) };
        if code == HRESULT(WBEM_S_TIMEDOUT.0) {
            return Err(AtkError::TimedOut {
                call: "IEnumWbemClassObject::Next",
                waited_ms: timeout.as_millis(),
            });
        }
        code.ok().map_err(failed("IEnumWbemClassObject::Next"))?;
        let [Some(object)] = next else {
            break;
        };
        if returned == 0 {
            break;
        }

        let mut name = Variant::empty();
        // SAFETY: a null-terminated wide string and an empty VARIANT, both
        // alive until the call has returned.
        unsafe {
            object.Get(
                PCWSTR(instance_name.as_ptr()),
                0,
                &raw mut name.0,
                None,
                None,
            )
        }
        .map_err(failed("IWbemClassObject::Get(InstanceName)"))?;
        let Some(name) = name.as_string() else {
            continue;
        };
        if is_atk_instance(&name) {
            let mut path = Variant::empty();
            // SAFETY: as above.
            unsafe {
                object.Get(
                    PCWSTR(relative_path.as_ptr()),
                    0,
                    &raw mut path.0,
                    None,
                    None,
                )
            }
            .map_err(failed("IWbemClassObject::Get(__RELPATH)"))?;
            let path = path.as_string().ok_or(AtkError::NoAtkInstance {
                found: vec![name.clone()],
            })?;
            return Ok((BSTR::from(path.as_str()), name));
        }
        found.push(name);
    }
    Err(AtkError::NoAtkInstance { found })
}
