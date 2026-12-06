# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The PawnIO installer HardwareCockpit carries, checked before it goes into anything
# for others: the setup package (build-installer.ps1) and the diagnostic
# bundle (build-diagnostic.ps1). Dot-sourced by them:
#
#   . (Join-Path $PSScriptRoot 'pawnio-setup.ps1')
#   $pawnio = Assert-PawnIOSetup -Root $root

# Checks crates\hwcockpit-ui\vendor\PawnIO_setup.exe and returns its path and
# version (`Path`, `Version`), or throws.
#
# The bundled PawnIO installer is redistributed unchanged (ADR-0013, and the
# licence permits nothing else). Checked here rather than trusted, because a
# file that quietly differs from what pawnio.txt claims would be shipped as
# though it were the official one.
#
# And it is not older than the oldest package the service uses (ADR-0013,
# `MINIMUM_PAWNIO` in crates\hwcockpit-hw\src\lib.rs): a package that carried
# one would put in place a driver its own service then refuses. The test
# `the_package_the_installer_carries_is_new_enough` asks the same on every run
# of test.ps1; this is the gate at the package itself.
function Assert-PawnIOSetup {
    param([Parameter(Mandatory)][string]$Root)

    $vendor = Join-Path $Root 'crates\hwcockpit-ui\vendor'
    $pinned = @{}
    foreach ($line in Get-Content (Join-Path $vendor 'pawnio.txt')) {
        if ($line -match '^\s*(version|sha256|source)\s*=\s*(.+?)\s*$') { $pinned[$Matches[1]] = $Matches[2] }
    }
    $driver = Join-Path $vendor 'PawnIO_setup.exe'
    if (-not (Test-Path $driver)) {
        throw "$driver is missing. Fetch the version from $($pinned.source)."
    }
    $digest = (Get-FileHash $driver -Algorithm SHA256).Hash.ToLower()
    if ($digest -ne $pinned.sha256) {
        throw "PawnIO_setup.exe does not match vendor\pawnio.txt.`n  expected: $($pinned.sha256)`n  found:    $digest"
    }
    Write-Host "PawnIO $($pinned.version) checked (SHA-256 matches)."

    $hwLib = Get-Content (Join-Path $Root 'crates\hwcockpit-hw\src\lib.rs') -Raw
    if ($hwLib -notmatch 'pub const MINIMUM_PAWNIO: &str = "([0-9.]+)";') {
        throw 'MINIMUM_PAWNIO not found in crates\hwcockpit-hw\src\lib.rs.'
    }
    $minimum = [version]$Matches[1]
    if ([version]$pinned.version -lt $minimum) {
        throw "PawnIO $($pinned.version) in the package is older than the service's minimum version $minimum."
    }
    return [pscustomobject]@{ Path = $driver; Version = $pinned.version }
}
