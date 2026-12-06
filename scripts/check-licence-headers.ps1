# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks that every source file of the project's own carries the MPL-2.0
# notice at its top (ADR-0010): the SPDX line as the file's first line - the
# second where a block comment opens on the first (`<!--`, `/*`), and one
# further down below a shebang or a doctype. Anywhere else it is not the
# file's header: on 2026-10-19 sixteen Rust files were found with it inside
# or below their first `#![...]` attribute, which a check for "somewhere near
# the top" had let through.
#
#   .\scripts\check-licence-headers.ps1
#
# Source files are those git knows with one of the extensions below, outside
# `docs/` - the documentation is not source, its mock-ups are pictures - and
# except the files a generator writes, which would lose a header at the next
# generation. A file ported from LibreHardwareMonitor carries the same SPDX
# line with its source citation beneath, and passes the same way.
#
# The same pass holds one convention of the Rust files under `crates/`, as it
# reads each of them anyway: code built only as a test stands behind a plain
# `#[cfg(test)]`, with any second condition in an attribute of its own.
# Clippy gives the allowances of `clippy.toml` to nothing else - an item
# behind one `cfg(all(test, ...))` is shipped code to it
# (`docs/05-development/rust-guidelines.md`, "What Clippy counts as a test";
# decided on 2026-11-15).
#
# Runs as part of `test.ps1`. Exits non-zero and names each file without a
# header and each attribute that joins `test` to another condition.

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# `.nsi` and `.nsh`: the setup package's NSIS script and its includes
# (`crates/hwcockpit-ui/windows/`, ADR-0219).
$extensions = @('.rs', '.js', '.mjs', '.cjs', '.cs', '.ps1', '.css', '.html', '.nsi', '.nsh')
# Written by a generator, and so without a header of their own: none at present.
$generated = @()
# `test` as a member of the `all(...)` of a `cfg` attribute, in either order
# and across lines. A `test` inside a nested `any(...)` does not match: such a
# condition builds its item outside tests as well, as in `folder.rs` of
# `hwcockpit-platform`, and is no test code.
$joinedTest = [regex]'#!?\[\s*cfg\(\s*all\(\s*(?:(?:[^()]|\([^()]*\))*?,\s*)?test\s*[,)]'

Push-Location $root
try {
    $files = & git ls-files
} finally {
    Pop-Location
}

$missing = @()
$joined = @()
$checked = 0
$rust = 0
foreach ($file in $files) {
    if ($file.StartsWith('docs/') -or $generated -contains $file) { continue }
    if ($extensions -notcontains [System.IO.Path]::GetExtension($file).ToLowerInvariant()) { continue }
    $path = Join-Path $root $file
    if (-not (Test-Path -LiteralPath $path)) { continue }
    $checked += 1
    $text = [System.IO.File]::ReadAllText($path).TrimStart([char]0xFEFF)
    if ($file.StartsWith('crates/') -and $file.EndsWith('.rs')) {
        $rust += 1
        foreach ($found in $joinedTest.Matches($text)) {
            $number = 1 + [regex]::Matches($text.Substring(0, $found.Index), "`n").Count
            $joined += "${file}:${number}"
        }
    }
    $lines = $text -split "`r?`n", 6
    $at = 0
    if ($lines.Count -gt 0 -and ($lines[0].StartsWith('#!/') -or $lines[0].ToLowerInvariant().StartsWith('<!doctype'))) {
        $at = 1
    }
    $first = if ($lines.Count -gt $at) { $lines[$at] } else { '' }
    $second = if ($lines.Count -gt $at + 1) { $lines[$at + 1] } else { '' }
    $opensBlock = $first.Trim() -eq '<!--' -or $first.Trim() -eq '/*'
    $line = if ($opensBlock) { $second } else { $first }
    if (-not $line.Contains('SPDX-License-Identifier: MPL-2.0')) {
        $missing += $file
    }
}

$failed = $false
if ($missing.Count -gt 0) {
    Write-Host ("Licence header missing or not at the start, in {0} of {1} files:" -f $missing.Count, $checked) -ForegroundColor Red
    foreach ($file in $missing) { Write-Host "  $file" }
    $failed = $true
}
if ($joined.Count -gt 0) {
    Write-Host ('Test code behind a single cfg(all(test, ...)), in {0} places - Clippy does not count it as a test. Two attributes, first #[cfg(test)], then the other condition (docs/05-development/rust-guidelines.md, "What Clippy counts as a test"):' -f $joined.Count) -ForegroundColor Red
    foreach ($place in $joined) { Write-Host "  $place" }
    $failed = $true
}
if ($failed) { exit 1 }

Write-Host ("Licence header: {0} files checked, all with an SPDX line." -f $checked)
Write-Host ("Test conditions: {0} Rust files under crates/ checked, none with cfg(all(test, ...))." -f $rust)
exit 0
