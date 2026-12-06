# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Builds the diagnostic bundle (docs\07-operations\support.md, "Building the
# diagnostic bundle").
#
#   .\scripts\build-diagnostic.ps1             # for one's own machines; unsigned where no certificate is named
#   .\scripts\build-diagnostic.ps1 -Release    # for others: from a clean tree, signed and checked where a certificate is named (ADR-0274)
#
# In this order:
#
# - with -Release, the refusals before anything is built: a working tree with
#   changes, an advisory `cargo deny` names that no dated exception lets
#   through (ADR-0261, `advisories.ps1`, shared with build-installer.ps1;
#   decided on 2026-11-18);
# - target\release\hwcockpitd.exe, the release build of the service, with the
#   rewritten paths and checked afterwards (ADR-0196, `build-paths.ps1`): a
#   program that goes to others names no path under the building user's
#   profile. The PDB beside it is checked as well and stays here;
# - the program signed, where a certificate is named, and then with -Release
#   its signature checked: signtool verify /pa, the signer the certificate
#   named, a timestamp (`signing.ps1`, shared with build-installer.ps1;
#   ADR-0274);
# - the bundle, target\release\bundle\diagnostic\HardwareCockpit_<version>_diagnostic\:
#   the program, `Bericht erstellen.cmd` and `LIESMICH.txt` as the repository
#   keeps them (crates\hwcockpitd\diagnostic), the PawnIO setup checked against
#   vendor\pawnio.txt (`pawnio-setup.ps1`), the licences an installation
#   carries, under the same names - with -Release the generated list of them
#   asked to be current first -, the source of the PawnIO modules as it
#   lies beside them (ADR-0291), with -Release and an exception
#   that held HardwareCockpit_<version>_advisory-exceptions.txt, and SHA256SUMS
#   naming them.
#
# The static C runtime comes from the `rustflags` of `.cargo\config.toml`,
# which the rewritten paths are added to and do not displace.

[CmdletBinding()]
param(
    # The certificate to sign with, by its SHA-1 thumbprint, or nothing to
    # build an unsigned program. Defaults to `HWCOCKPIT_SIGN_THUMBPRINT`, as
    # for the setup package. The bundle starts the program with
    # administrator rights on a machine the developer cannot get at; unsigned,
    # nobody there can tell it from one somebody changed on the way.
    [string]$Thumbprint = $env:HWCOCKPIT_SIGN_THUMBPRINT,

    # A bundle for others: it stops on a working tree with changes and while
    # an advisory nobody let through is named; signed where a certificate is
    # named, it checks the signature before SHA256SUMS vouches for the
    # program, and without one it is built unsigned and says so (ADR-0274).
    [switch]$Release
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

. (Join-Path $PSScriptRoot 'build-paths.ps1')
. (Join-Path $PSScriptRoot 'signing.ps1')
. (Join-Path $PSScriptRoot 'pawnio-setup.ps1')
. (Join-Path $PSScriptRoot 'advisories.ps1')

# A release, refused before anything is built rather than after, as the
# setup package's is (build-installer.ps1, ADR-0227): a bundle for others
# is built from a commit, so that what it carries can be named.
if ($Release) {
    $changes = & git -C $root status --porcelain --untracked-files=normal
    if ($LASTEXITCODE -ne 0) { throw "git status failed ($LASTEXITCODE)." }
    if ($changes) {
        throw "A diagnostic bundle for others is built only from a state without changes. Open are:`n$($changes -join "`n")"
    }
    $commit = & git -C $root rev-parse HEAD
    if ($LASTEXITCODE -ne 0) { throw "git rev-parse failed ($LASTEXITCODE)." }
    # The licence list the bundle carries as DEPENDENCY-LICENSES.txt follows
    # from the dependencies; asked as the setup package asks it
    # (build-installer.ps1). It needs cargo-about, and says how to install it
    # where it is missing.
    Write-Host 'Checking the list of third parties ...'
    & (Join-Path $PSScriptRoot 'generate-notices.ps1') -Check
    # As the setup package waits (ADR-0261), with the same exceptions: the
    # service in the bundle runs elevated on a machine nobody here can reach
    # (decided on 2026-11-18).
    $heldExceptions = Assert-Advisories -Exceptions $advisoryExceptions -Days $advisoryExceptionDays
    Write-Host "Release from commit $commit"
}

# Checked before the build, so that a missing setup is said in a second.
$pawnio = Assert-PawnIOSetup -Root $root

$triple = Get-HostTriple
Write-Host "Zielsystem: $triple"
$buildPaths = Initialize-BuildPaths -Root $root -Triple $triple
$pathConfig = $buildPaths.Config

Write-Host 'Building the service (release) ...'
# `--bin`, so that cargo builds the service's program itself and nothing
# beside it. --locked: this is a program that goes to others.
Push-Location $root
try {
    Invoke-WithBuildPaths -Paths $buildPaths -Build {
        & cargo build --release --locked --config $pathConfig -p hwcockpitd --bin hwcockpitd
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)." }
}
finally {
    Pop-Location
}

Write-Host 'Checking the program and the debug symbols ...'
$program = Join-Path $root 'target\release\hwcockpitd.exe'
Assert-BuildOutput -Program $program `
    -OtherBuild 'Neu bauen.' `
    -NotPassedOn 'The program must not be passed on like this.' | Out-Null

# Signed after the check of its paths, which reads the file as it was built;
# the signature changes the file, so SHA256SUMS comes after it.
Set-Signature $program
if ($Release -and $Thumbprint) {
    Write-Host 'Checking the signature ...'
    Assert-Signature $program
}

$manifest = Get-Content (Join-Path $root 'crates\hwcockpitd\Cargo.toml') -Raw
if ($manifest -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
    throw 'The version in crates\hwcockpitd\Cargo.toml cannot be found.'
}
$version = $Matches[1]

# The bundle, made afresh: nothing of an earlier one is left in it.
$bundle = Join-Path $root "target\release\bundle\diagnostic\HardwareCockpit_${version}_diagnostic"
if (Test-Path -LiteralPath $bundle) { Remove-Item -Recurse -Force -LiteralPath $bundle }
New-Item -ItemType Directory -Force -Path $bundle | Out-Null
$kept = Join-Path $root 'crates\hwcockpitd\diagnostic'
# The source of the PawnIO modules built into the program, the archive of
# their release as it lies beside them (ADR-0291): the bundle passes the
# modules on, so it carries their source, whole and under the archive's own
# name. One such archive is there, the one of the modules' release
# (crates\hwcockpit-hw\src\modules.rs, whose tests hold it to its digest).
$modules = Join-Path $root 'crates\hwcockpit-hw\modules'
$source = @(Get-ChildItem -LiteralPath $modules -Filter 'PawnIO.Modules-*-source.zip' -File)
if ($source.Count -ne 1) {
    throw "Beside the modules there is not exactly one source archive (PawnIO.Modules-*-source.zip in $modules), but $($source.Count)."
}
$files = @(
    @{ From = $program; Name = 'hwcockpitd.exe' },
    @{ From = (Join-Path $kept 'Bericht erstellen.cmd'); Name = 'Bericht erstellen.cmd' },
    @{ From = (Join-Path $kept 'LIESMICH.txt'); Name = 'LIESMICH.txt' },
    @{ From = $pawnio.Path; Name = 'PawnIO_setup.exe' },
    # The licences, under the names an installation gives them
    # (installer.nsi): the program is passed on, and the PawnIO modules and
    # every crate built into it with it.
    @{ From = (Join-Path $root 'LICENSE'); Name = 'LICENSE.txt' },
    @{ From = (Join-Path $root 'THIRD-PARTY-NOTICES'); Name = 'THIRD-PARTY-NOTICES.txt' },
    @{ From = (Join-Path $root 'crates\hwcockpit-hw\modules\LICENSE-LGPL-2.1.txt'); Name = 'LICENSE-LGPL-2.1.txt' },
    @{ From = (Join-Path $root 'docs\08-legal\third-party.md'); Name = 'DEPENDENCY-LICENSES.txt' },
    @{ From = $source[0].FullName; Name = $source[0].Name }
)
foreach ($file in $files) {
    Copy-Item -LiteralPath $file.From -Destination (Join-Path $bundle $file.Name)
}

# The format `sha256sum -c` reads, one line per file of the bundle, taken
# from the copies in it.
$sums = ''
foreach ($file in $files) {
    $digest = (Get-FileHash -LiteralPath (Join-Path $bundle $file.Name) -Algorithm SHA256).Hash.ToLower()
    $sums += "$digest  $($file.Name)`n"
}
# An advisory a release let through, in the bundle and named in SHA256SUMS
# (ADR-0261); nothing where nothing was let through.
if ($Release) {
    $sums += Write-AdvisoryRecord -Held $heldExceptions -Path (Join-Path $bundle "HardwareCockpit_${version}_advisory-exceptions.txt")
}
[IO.File]::WriteAllText((Join-Path $bundle 'SHA256SUMS'), $sums, [Text.UTF8Encoding]::new($false))

$item = Get-Item $program
Write-Host ''
Write-Host "Done: $bundle"
Write-Host ("Program: {0:N1} MB, PawnIO {1}; SHA256SUMS beside it." -f ($item.Length / 1MB), $pawnio.Version)
Write-Host 'The PDB beside target\release\hwcockpitd.exe stays here.'
if ($Thumbprint) {
    Write-Host "Signed with certificate $Thumbprint, timestamp from $signTimestamp."
}
if ($Release -and $Thumbprint) {
    Write-Host "Release from commit $commit, signature checked."
}
elseif ($Release) {
    Write-Host "Release from commit $commit, not signed (ADR-0274)."
}
if (-not $Thumbprint) {
    Write-Host ''
    Write-Host 'WARNING: hwcockpitd.exe is not signed.' -ForegroundColor Yellow
    Write-Host 'The bundle starts it with administrator rights; whether it was altered on'
    Write-Host 'the way shows on another machine only by a comparison with SHA256SUMS from'
    Write-Host 'where the bundle came from. Sign with -Thumbprint <SHA-1>.'
}
