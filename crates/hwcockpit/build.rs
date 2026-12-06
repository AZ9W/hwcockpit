// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Build script of the command line.
//!
//! Two things: which build this is (ADR-0128), and where the loader looks for
//! the DLLs in the import table.

// `commit`, `committed` and `identity`, shared with the service and the
// window (ADR-0128).
include!("../../build/identity.rs");

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    identity();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // 0x800 is `LOAD_LIBRARY_SEARCH_SYSTEM32`, as for the service
    // (`hwcockpitd/build.rs`). The command line is started elevated by the
    // interface for what only `manage` may do (ADR-0006), and imports resolved
    // before `main` are out of reach of `restrict_dll_search`; only the linker
    // can narrow them. Verified with `dumpbin /dependents` on 2026-10-04,
    // debug and release: kernel32, advapi32, ntdll and the API set
    // api-ms-win-core-synch-l1-2-0, which the loader resolves through its
    // schema and not by searching - nothing outside System32.
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
}
