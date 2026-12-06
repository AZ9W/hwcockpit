// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! The crate's names as a program of anybody else's reaches them.
//!
//! The modules that hold the protocol, the framing, the client and the
//! waiting are private, and every public name in them is used from the
//! root: one path for each. That a type is not left without a name is
//! `unnameable_types` in the workspace's `Cargo.toml`; this is that the names
//! which used to be reached through a module alone, before the modules were
//! closed, are still there.

use std::time::Duration;

use hwcockpit_ipc::{
    Backoff, Build, JSONRPC, MAX_FRAME_BYTES, MAX_WAITING, Minute, error_code, exit_code, methods,
};

#[test]
fn what_a_module_alone_used_to_name_is_named_at_the_root() {
    assert_eq!(JSONRPC, "2.0");
    assert_eq!(MAX_FRAME_BYTES, 4 * 1024 * 1024);
    assert_eq!(MAX_WAITING, 600);
    assert_eq!(error_code::CONFIG_SEALED, -32012);
    let minute: Minute = (Some(40.0), Some(45.5), Some(51.0));
    assert_eq!(minute.1, Some(45.5));
    assert!(std::any::type_name::<Build>().ends_with("::Build"));

    let mut backoff = Backoff::new();
    let first = backoff.interval();
    backoff.lengthen();
    assert!(backoff.interval() > first);
    backoff.reset();
    assert_eq!(backoff.interval(), first);
    assert!(first > Duration::ZERO);
}

#[test]
fn the_namespaces_stay_modules() {
    assert_eq!(exit_code::OK, 0);
    assert_eq!(
        <methods::ConfigPutStored as methods::Method>::NAME,
        "config.put"
    );
}
