# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Takes the pictures of the user guide from the egui window and its made-up
# service (ADR-0218, "The made-up service").
#
#   .\scripts\guide-screenshots.ps1
#   .\scripts\guide-screenshots.ps1 -Grep battery     # the pictures whose name holds it
#   .\scripts\guide-screenshots.ps1 --grep battery    # the same, as it was called before
#
# Draws every page and state listed in `crates/hwcockpit-ui/src/pictures/guide.rs`
# without a window, in English, and writes one PNG each to
# `docs/user-guide/images/`, over the pictures that are there. The machine in
# them is the made-up service's (`crates/hwcockpit-ui/src/mock.rs`), never a
# real one, at a fixed moment: the same code draws the same pictures, except
# for the time of day, which the window says in this machine's time zone.
# Look at the pictures before committing them.
#
# Draws with wgpu on the processor's own adapter (WARP), so it needs no
# graphics card. Exits non-zero if a picture could not be
# drawn or written, and says which.

param(
    # Only the pictures whose name holds this.
    [string]$Grep
)

$ErrorActionPreference = 'Continue'
$root = Split-Path -Parent $PSScriptRoot

# `--grep <name>` as well as `-Grep <name>`.
if (-not $Grep -and $args.Count -ge 2 -and $args[0] -eq '--grep') {
    $Grep = $args[1]
}
if ($Grep) {
    $env:HWCOCKPIT_SHOTS = $Grep
} else {
    Remove-Item Env:HWCOCKPIT_SHOTS -ErrorAction SilentlyContinue
}

& cargo test -p hwcockpit-ui --features mock --locked --manifest-path (Join-Path $root 'Cargo.toml') pictures_of_the_user_guide -- --ignored --nocapture
$result = $LASTEXITCODE
Remove-Item Env:HWCOCKPIT_SHOTS -ErrorAction SilentlyContinue

if ($result -eq 0) {
    Write-Host 'Pictures of the user guide written: docs\user-guide\images' -ForegroundColor Green
    exit 0
}

Write-Host 'Failed: not every picture could be drawn (see above).' -ForegroundColor Red
exit 1
