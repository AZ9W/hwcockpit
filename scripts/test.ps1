# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Runs every check in this repository that does not need a network or a
# certificate: the crates, the window against its made-up service, the
# configuration's schema, Clippy and rustdoc as CI runs them, and the
# documentation's references into all of it.
#
#   .\scripts\test.ps1
#   .\scripts\test.ps1 -Nextest     # the crates with cargo-nextest
#
# # Why one command and not `cargo test` alone
#
# `cargo test --workspace` is what everybody runs out of habit, and it leaves
# out what sits behind a feature nothing in the workspace switches on: the
# schema's test and every test of the window against its made-up service.
# A second command is a command that gets forgotten - that is how a defect in
# the window's charts once reached a user with nothing to run the three lines
# of test that would have caught it (found on 2026-09-27). So everything
# runs from here, and this is what the conventions name.
#
# Exits non-zero if any step fails, and says which. Every step runs even when
# an earlier one fails: two failures are worth seeing together.

param(
    # The crates with `cargo-nextest` instead of `cargo test` (below).
    [switch]$Nextest
)

$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot

$failed = @()

Write-Host ''
Write-Host 'Crates ------------------------------------------------------' -ForegroundColor Cyan
# `--locked` here as everywhere else: a run that quietly
# resolved a newer dependency would be testing something other than what the
# developer has, and the first anyone would hear of it is a CI failure nobody
# can reproduce.
#
# `--no-fail-fast` as well: without it the first test program that fails
# stops `cargo test` before the next, so a run names the failures of one
# program and leaves the rest unknown - in CI, half an hour a round.
#
# With `cargo-nextest` on request, `-Nextest`: each test in a
# process of its own, so one that leaves a global behind or hangs takes only
# itself down. Not the default since 2026-10-23: on Windows a process per test
# costs more than it saves, and the gate took twice as long with it
# (`docs/06-quality/test-strategy.md`). nextest does not run doctests, so they
# follow on their own with `cargo test --doc`. Asked for where nextest is not
# installed, `cargo test` runs both, and says so.
$manifest = Join-Path $root 'Cargo.toml'
if ($Nextest -and (Get-Command cargo-nextest -ErrorAction SilentlyContinue)) {
    & cargo nextest run --workspace --no-fail-fast --locked --manifest-path $manifest
    if ($LASTEXITCODE -ne 0) { $failed += 'cargo nextest run --workspace' }
    & cargo test --workspace --doc --no-fail-fast --locked --manifest-path $manifest
    if ($LASTEXITCODE -ne 0) { $failed += 'cargo test --workspace --doc' }
} else {
    if ($Nextest) {
        Write-Host 'cargo-nextest is missing - the crates run with `cargo test` (install: `cargo install cargo-nextest --locked`).' -ForegroundColor Yellow
    }
    & cargo test --workspace --no-fail-fast --locked --manifest-path $manifest
    if ($LASTEXITCODE -ne 0) { $failed += 'cargo test --workspace' }
}

# The configuration's JSON schema, `crates/hwcockpit-config/config.schema.json`
# (ADR-0008). Its derive sits behind the feature `schema`, which nothing in
# the workspace switches on, so the test that generates it afresh and
# compares runs here with the feature.
& cargo test -p hwcockpit-config --features schema --locked --manifest-path (Join-Path $root 'Cargo.toml') schema
if ($LASTEXITCODE -ne 0) { $failed += 'cargo test -p hwcockpit-config --features schema' }

# The protocol's OpenRPC document, `crates/hwcockpit-ipc/openrpc.json`
# (ADR-0232), generated from the table of methods and the messages' types.
# Its derives sit behind the feature `schema` for the same reason.
& cargo test -p hwcockpit-ipc --features schema --locked --manifest-path (Join-Path $root 'Cargo.toml') schema
if ($LASTEXITCODE -ne 0) { $failed += 'cargo test -p hwcockpit-ipc --features schema' }

# The window with its made-up service (ADR-0218): the service and its
# parity with the answers kept in `crates/hwcockpit-ui/src/mock/golden.json`
# (`crates/hwcockpit-ui/src/mock/parity.rs`), and every test that drives the
# window against it - the pages pressed through, the keys, the screen
# reader's tree of every picture (`crates/hwcockpit-ui/src/testing.rs`,
# `pictures.rs`). They sit behind the feature `mock`, which nothing in the
# workspace switches on, so they run here with it, as the schema does above -
# all of them, without a filter by name: until 2026-11-04 the word `mock`
# stood at the end of this line and ran only the tests whose path holds it,
# 126 of the 179 the feature adds. Measured that day on the development
# machine with everything built: 7.5 s with the filter, 36 s without; the
# crate's other tests run here a second time for it.
& cargo test -p hwcockpit-ui --features mock --no-fail-fast --locked --manifest-path (Join-Path $root 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { $failed += 'cargo test -p hwcockpit-ui --features mock' }

Write-Host ''
Write-Host 'Clippy ------------------------------------------------------' -ForegroundColor Cyan
# CI's own step, through the same alias (`.cargo/config.toml`): every target
# and every feature, warnings as errors. Until 2026-11-13 the conventions named
# a Clippy without `--all-features` beside this script, and a warning in code
# behind the feature `schema` passed every local run and would have failed CI.
# Run from the root, because whatever is
# appended to the alias lands after its `--` and stops clippy-driver.
Push-Location $root
& cargo lint
if ($LASTEXITCODE -ne 0) { $failed += 'cargo lint' }
Pop-Location

Write-Host ''
Write-Host 'Rustdoc -----------------------------------------------------' -ForegroundColor Cyan
# CI's step as well, and for the same reason: nine broken links in the
# documentation of three crates stood unnoticed, because nothing local built
# it with warnings as errors. `--keep-going` says every crate's at
# once instead of the first one's. The flag is set for this one command and
# put back: on the doctests above it would have turned their warnings into
# failures.
$rustdocFlags = $env:RUSTDOCFLAGS
$env:RUSTDOCFLAGS = '-D warnings'
& cargo doc --workspace --no-deps --locked --keep-going --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { $failed += 'cargo doc' }
if ($null -eq $rustdocFlags) {
    Remove-Item Env:RUSTDOCFLAGS
} else {
    $env:RUSTDOCFLAGS = $rustdocFlags
}

Write-Host ''
Write-Host 'Doc paths --------------------------------------------------' -ForegroundColor Cyan
# Same argument as the window's tests above, one rung further out: ADR-0054 asks
# every statement about the system to name a place in the code, which makes a
# citation a second thing to keep in step. This is the half of that a machine
# can check.
& pwsh -NoProfile -File (Join-Path $PSScriptRoot 'check-docs.ps1')
if ($LASTEXITCODE -ne 0) { $failed += 'check-docs.ps1' }

Write-Host ''
Write-Host 'Licence header, test conditions ----------------------------' -ForegroundColor Cyan
# Every source file of the project's own carries the MPL-2.0 notice
# (ADR-0010); a new file without one is caught here and not at publication.
# The same pass fails on code built only as a test behind one
# `cfg(all(test, ...))`, which Clippy does not count as a test
# (`docs/05-development/rust-guidelines.md`, "What Clippy counts as a test").
& pwsh -NoProfile -File (Join-Path $PSScriptRoot 'check-licence-headers.ps1')
if ($LASTEXITCODE -ne 0) { $failed += 'check-licence-headers.ps1' }
# `THIRD-PARTY-NOTICES` lists every file whose header says it is ported, and
# none that is gone: the list is written by hand, and a file ported since
# was missing from it without anything noticing.
& pwsh -NoProfile -File (Join-Path $PSScriptRoot 'check-notices.ps1')
if ($LASTEXITCODE -ne 0) { $failed += 'check-notices.ps1' }

Write-Host ''
Write-Host 'Compatibility list -----------------------------------------' -ForegroundColor Cyan
# The mainboard chips' table of `docs\user-guide\compatibility.md` is
# generated from the levels of the register families (ADR-0290): printed
# afresh and compared here, so that the user's list says what the code says.
& pwsh -NoProfile -File (Join-Path $PSScriptRoot 'generate-compatibility.ps1') -Check
if ($LASTEXITCODE -ne 0) { $failed += 'generate-compatibility.ps1 -Check' }

Write-Host ''
if ($failed.Count -eq 0) {
    Write-Host 'All tests passed.' -ForegroundColor Green
    exit 0
}

Write-Host ('Failed: ' + ($failed -join ', ')) -ForegroundColor Red
exit 1
