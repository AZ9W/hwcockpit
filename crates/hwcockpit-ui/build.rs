// SPDX-License-Identifier: MPL-2.0
//
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.

//! Build script of the window (ADR-0218).
//!
//! What the program needs before it is compiled:
//!
//! - **Which build this is** (ADR-0095, ADR-0128): the commit and its day,
//!   by `build/identity.rs`, which the service and the command line include
//!   as well - so that the info page and the service's page compare three
//!   builds named the same way (`control::own_build`).
//! - **The program's resources**: the icon under the identifier the window
//!   loads it by (`ICON_ID`), the version resource with the product's name,
//!   and the manifest that asks for the common controls of version 6.
//!   Explorer shows the program by its icon, the task bar and Alt+Tab by the
//!   window's (`app.rs`), and Windows' list of processes by its description.
//!
//! The resource script is compiled by `rc.exe` of the Windows SDK, which
//! `embed-resource` finds, as the service's build script has its message
//! table compiled (`crates/hwcockpitd/build.rs`).

#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "a build script has nobody to hand an error to: it fails loudly, or the program ships without its icon"
)]

// Which checkout this was built from, and the day of that commit: `commit`,
// `committed` and `identity`, shared with the service and the command line
// so that the three name their build the same way (ADR-0095, ADR-0128).
include!("../../build/identity.rs");

/// The identifier the icon is kept under: Windows' own for an
/// application's icon, `IDI_APPLICATION`, which the window loads
/// (`app::ICON`).
const ICON_ID: u16 = 32512;

/// The product's name: the version resource's `ProductName` and
/// `FileDescription`.
const PRODUCT: &str = "HardwareCockpit";

/// The company, for want of a publisher: the first part of the program's
/// identifier `hwcockpit.ui` (`notify::APP_ID`).
const COMPANY: &str = "hwcockpit";

/// The program's manifest: the common controls of version 6, which Windows'
/// own dialogs and menus are drawn with.
const MANIFEST: &str = r#"<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="6.0.0.0"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
</assembly>"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=icons/icon.ico");
    identity();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    // Where the loader looks for the DLLs named in the import table: 0x800 is
    // `LOAD_LIBRARY_SEARCH_SYSTEM32`. These are resolved before `main`, so
    // `restrict_dll_search` in `window.rs` cannot reach them; only the
    // linker can. Every import of the program is a System32 library but
    // comctl32, which the manifest below asks for in version 6 - and that
    // one is redirected to WinSxS by the activation context before any
    // search path is consulted, so the flag leaves it found where it was
    // (the module's path, looked at on 2026-11-11, `dumpbin /dependents`
    // for the list).
    println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");

    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let manifest = std::path::PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"),
    );
    let icon = manifest.join("icons").join("icon.ico");
    let version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION");
    let script = out.join("window.rc");
    std::fs::write(
        &script,
        resource_script(&version, &icon.display().to_string()),
    )
    .expect("the resource script");
    // To the program alone: the tests are no program anybody sees.
    match embed_resource::compile(&script, embed_resource::NONE) {
        embed_resource::CompilationResult::Ok => {}
        other => panic!("the window's resources could not be built: {other:?}"),
    }
}

/// The resource script: UTF-8, the version resource with the language left
/// neutral, the icon, the manifest as resource 1 of type 24
/// (`RT_MANIFEST`).
fn resource_script(version: &str, icon: &str) -> String {
    let numbers = numbers_of(version);
    let mut lines: Vec<String> = vec![
        "#pragma code_page(65001)".to_owned(),
        "1 VERSIONINFO".to_owned(),
        format!("FILEVERSION {numbers}"),
        format!("PRODUCTVERSION {numbers}"),
        // `VOS_NT_WINDOWS32`, `VFT_APP`, no subtype, `VS_FFI_FILEFLAGSMASK`
        // and no flags.
        "FILEOS 0x40004".to_owned(),
        "FILETYPE 0x1".to_owned(),
        "FILESUBTYPE 0x0".to_owned(),
        "FILEFLAGSMASK 0x3f".to_owned(),
        "FILEFLAGS 0x0".to_owned(),
        "{".to_owned(),
        "BLOCK \"StringFileInfo\"".to_owned(),
        "{".to_owned(),
        "BLOCK \"000004b0\"".to_owned(),
        "{".to_owned(),
    ];
    for (key, value) in [
        ("CompanyName", COMPANY),
        ("FileDescription", PRODUCT),
        ("FileVersion", version),
        ("ProductName", PRODUCT),
        ("ProductVersion", version),
    ] {
        lines.push(format!("VALUE \"{key}\", \"{}\"", escaped(value)));
    }
    lines.extend(
        [
            "}",
            "}",
            "BLOCK \"VarFileInfo\" {",
            "VALUE \"Translation\", 0x0, 0x04b0",
            "}",
            "}",
        ]
        .map(str::to_owned),
    );
    lines.push(format!("{ICON_ID} ICON \"{}\"", escaped(icon)));
    lines.push("1 24".to_owned());
    lines.push("{".to_owned());
    for line in MANIFEST.lines() {
        lines.push(format!("\" {} \"", escaped(line.trim())));
    }
    lines.push("}".to_owned());
    lines.join(
        "
",
    ) + "
"
}

/// A version's four numbers for the version resource: `0.1.0` as
/// `0, 1, 0, 0` - its major, minor and patch, and nought where the fourth
/// would be.
fn numbers_of(version: &str) -> String {
    let mut parts = version
        .split(['.', '-', '+'])
        .take(3)
        .map(|part| part.parse::<u16>().unwrap_or(0));
    let mut next = || parts.next().unwrap_or(0);
    let (major, minor, patch) = (next(), next(), next());
    format!("{major}, {minor}, {patch}, 0")
}

/// A string as a resource script takes it between quotes: a backslash
/// doubled, a quote doubled.
fn escaped(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\"\"")
}
