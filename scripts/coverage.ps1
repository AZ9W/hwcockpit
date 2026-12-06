# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Measures how much of this repository its tests reach.
#
#   .\scripts\coverage.ps1
#
# This is the one definition, and `.github/workflows/heavy.yml` calls it
# rather than repeating the commands: a workflow that ran something other
# than what a person runs by hand would answer a different question than the
# one they asked.
#
# # Why this is not part of `test.ps1`
#
# `test.ps1` is what runs before every commit, and it has to stay quick enough
# that nobody is tempted to skip it. Coverage instruments every crate and
# rebuilds the workspace from scratch, which takes minutes rather than
# seconds; a check that long would be a check that gets skipped, and then the
# tests would go with it.
#
# So this is its own command, for the moments when the question is "what is
# not reached" rather than "is anything broken". The number is not a goal and
# no gate watches it: it is a map of where the tests are not, and what to do
# with a thin spot is a judgement about that spot - `diagnose.rs` is thin
# because it writes a report nobody can assert against, and `nvapi.rs` is thin
# because the card it talks to is not in the build server.
#
# # What it needs
#
# `cargo llvm-cov` and the `llvm-tools-preview` component:
#
#       rustup component add llvm-tools-preview
#       cargo install cargo-llvm-cov --locked
#
# Both are development tools and neither is linked into anything that ships.

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

Write-Host ''
Write-Host 'Crates -------------------------------------------------------'
Push-Location $root
try {
    # Hardware tests are excluded here as they are everywhere else: they drive
    # real fans and need a release in this conversation (AGENTS.md).
    cargo llvm-cov --workspace --summary-only
    if ($LASTEXITCODE -ne 0) { throw 'cargo llvm-cov aborted.' }
}
finally {
    Pop-Location
}

Write-Host ''
Write-Host 'Measured. The figure is a map, not a target.'
