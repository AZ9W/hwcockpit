// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! A first argument that is no command is said to the person and not written to
//! the log.
//!
//! The log goes into diagnostic bundles, and a first argument that is no
//! command may be a path or an account, as any other argument may. The
//! command line's own log is `cli.<date>.log` under `%LOCALAPPDATA%`
//! (`hwcockpit_platform::userlog`), pointed here at a folder of the test's
//! own.

use std::process::Command;

use hwcockpit_ipc::exit_code::MISUSE;

#[test]
fn an_unknown_first_argument_is_logged_as_unknown_and_not_as_typed() {
    let folder =
        std::env::temp_dir().join(format!("hwcockpit-unknown-command-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder of the test's own");
    let typed = r"D:\Konten\beispiel-konto.json";

    let ended = Command::new(env!("CARGO_BIN_EXE_hwcockpit"))
        .arg(typed)
        .env("LOCALAPPDATA", &folder)
        .env_remove("HWCOCKPIT_LOG")
        .output()
        .expect("it ends");
    let logs = folder.join("HardwareCockpit").join("logs");
    let logged: String = std::fs::read_dir(&logs)
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
                .collect()
        })
        .unwrap_or_default();
    let _ = std::fs::remove_dir_all(&folder);

    let said = String::from_utf8_lossy(&ended.stderr);
    assert_eq!(ended.status.code(), Some(MISUSE), "{said}");
    assert!(said.contains(typed), "said to the person as typed: {said}");
    // An elevated run - a CI's, for one - keeps no file in the user's
    // profile, nor one that cannot tell (`hwcockpit_platform::userlog`):
    // there it is that nothing was logged that holds.
    if !matches!(hwcockpit_platform::is_elevated(), Ok(false)) {
        assert!(logged.is_empty(), "{logged}");
        return;
    }
    assert!(logged.contains("command=\"unknown\""), "{logged}");
    assert!(!logged.contains("beispiel-konto"), "{logged}");
}
