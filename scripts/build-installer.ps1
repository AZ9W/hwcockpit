# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Builds HardwareCockpit's setup package for Windows (ADR-0040, ADR-0219).
#
#   .\scripts\build-installer.ps1             # for one's own machine; unsigned where no certificate is named
#   .\scripts\build-installer.ps1 -Release    # for others: from a clean tree, signed and checked where a certificate is named (ADR-0274)
#
# In this order:
#
# - with -Release, the refusals before anything is built: a working tree
#   with changes, a SECURITY.md that names no link to the
#   repository's private reporting on GitHub yet (ADR-0273), an advisory
#   `cargo deny` names that no dated exception lets through (ADR-0261);
# - the licence list docs\08-legal\third-party.md checked to be current
#   (generate-notices.ps1 -Check), since the package carries it;
# - the three programs in release, with the rewritten paths (ADR-0196):
#   target\release\hwcockpit-ui.exe, hwcockpitd.exe and hwcockpit.exe, which an
#   installation names hwcockpit-ui.exe, hwcockpit-service.exe and
#   hwcockpit-cli.exe (ADR-0096, ADR-0130);
# - the bundled PawnIO installer, checked against vendor\pawnio.txt and the
#   service's minimum version (ADR-0013);
# - target\release\bundle\symbols\HardwareCockpit_<version>_symbols.zip with the PDBs
#   of the three programs, which is not shipped (ADR-0196);
# - the three programs signed, where a certificate is named;
# - the start menu's name for notifications and the class a press in the
#   notification centre reaches, written into a probe shortcut by the
#   package's own code and read back (ADR-0219, ADR-0245);
# - target\release\bundle\nsis\HardwareCockpit_<version>_x64-setup.exe, compiled by
#   makensis from crates\hwcockpit-ui\windows\installer.nsi, signed where a
#   certificate is named;
# - with -Release and a certificate named, every signature checked - the
#   programs, the package and the uninstaller inside it: signtool verify /pa,
#   the signer the certificate named, a timestamp;
# - HardwareCockpit_<version>_sbom.cdx.json beside the package, the list of the
#   crates in the programs (write-sbom.ps1, ADR-0227), with -Release and
#   an exception that held HardwareCockpit_<version>_advisory-exceptions.txt
#   (ADR-0261), and SHA256SUMS naming them.
#
# What the package does is that script's business; what it does with the
# service beyond copying files - calling hwcockpit-service.exe --install, the
# same code a developer runs by hand (ADR-0040) - is said there.
#
# NSIS 3.11 or newer has to be on the build machine (docs\05-development\build.md):
# where HWCOCKPIT_MAKENSIS names makensis.exe, that one; else the one on the
# path; else the one NSIS's own setup puts under Program Files (x86).

[CmdletBinding()]
param(
    # Skips the Rust build and checks whatever is already in target\release.
    [switch]$SkipBuild,

    # The certificate to sign with, by its SHA-1 thumbprint, or nothing to
    # build unsigned programs. Defaults to `HWCOCKPIT_SIGN_THUMBPRINT`,
    # so a build machine can be set up once instead of at every call.
    #
    # Unsigned is not a quiet option: a service that runs as LocalSystem and a
    # package that brings a kernel driver are exactly what SmartScreen warns
    # about, and without a signature nobody can tell a tampered program from
    # the genuine one. The script says so at the end rather than pretending the
    # artefact is finished.
    [string]$Thumbprint = $env:HWCOCKPIT_SIGN_THUMBPRINT,

    # A package for others (ADR-0227; ADR-0274). It stops on a working
    # tree with changes, with -SkipBuild, while SECURITY.md names no link to
    # report to (ADR-0273) and while an advisory nobody let through is named
    # (ADR-0261). It is signed where a certificate is named, and then checks
    # every signature before it writes SHA256SUMS; without one it is built
    # unsigned, and the end of the build says so (ADR-0274, decided on
    # 2026-11-19).
    [switch]$Release
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# What SECURITY.md says until the repository is on GitHub and its private
# vulnerability reporting is open (ADR-0273). A package for others with that
# line would send a reporter nowhere.
$reportingPlaceholder = 'REPORTING-LINK-NOT-SET'

# What it says instead: the link to that reporting, with the repository's
# owner and name written in (ADR-0273).
$reportingLink = 'https://github\.com/[^/\s<>]+/[^/\s<>]+/security/advisories/new'

# The advisories a release waits for, their list of dated exceptions and the
# record of the ones that held (ADR-0261), shared with build-diagnostic.ps1:
# `$advisoryExceptions`, `$advisoryExceptionDays`, `Assert-Advisories`,
# `Write-AdvisoryRecord` (advisories.ps1).
. (Join-Path $PSScriptRoot 'advisories.ps1')

# A release, refused before anything is built rather than after (ADR-0227,
# A2). The working tree is asked through git: a package for others is built
# from a commit, so that what it carries can be named - and a change nobody
# committed is a change nobody can name.
if ($Release) {
    if ($SkipBuild) {
        throw 'A release builds its programs itself: -SkipBuild would take whatever is in target\release.'
    }
    $changes = & git -C $root status --porcelain --untracked-files=normal
    if ($LASTEXITCODE -ne 0) { throw "git status failed ($LASTEXITCODE)." }
    if ($changes) {
        throw "A release is built only from a state without changes. Open are:`n$($changes -join "`n")"
    }
    $commit = & git -C $root rev-parse HEAD
    if ($LASTEXITCODE -ne 0) { throw "git rev-parse failed ($LASTEXITCODE)." }
    $policy = Join-Path $root 'SECURITY.md'
    if (-not (Test-Path -LiteralPath $policy -PathType Leaf) -or
        (Select-String -LiteralPath $policy -SimpleMatch $reportingPlaceholder -Quiet) -or
        -not (Select-String -LiteralPath $policy -Pattern $reportingLink -Quiet)) {
        throw ('SECURITY.md names no link yet for the private reporting of vulnerabilities ' +
            "($reportingPlaceholder). A package for others needs it (ADR-0227, ADR-0273).")
    }
    $heldExceptions = Assert-Advisories -Exceptions $advisoryExceptions -Days $advisoryExceptionDays
    Write-Host "Release from commit $commit"
}

# Signing and checking a signature - `$signTimestamp`, `Set-Signature`,
# `Assert-Signature` -, shared with build-diagnostic.ps1 (signing.ps1).
. (Join-Path $PSScriptRoot 'signing.ps1')

# `makensis.exe`, the NSIS compiler. Looked up before anything is built, so a
# machine without it learns so in a second rather than after the build.
#
# 3.11 at least. 3.08 brought `!uninstfinalize`, with which the uninstaller
# is signed while it is compiled (installer.nsi); 3.09 closed a weak access
# list on the uninstaller's temporary folder (CVE-2023-37378), 3.11 a race
# on the plug-ins' temporary folder that gives SYSTEM to whoever wins it
# where the setup runs as SYSTEM (CVE-2025-43715). The package is a setup
# that runs elevated, and so are the two.
function Find-MakeNsis {
    if ($env:HWCOCKPIT_MAKENSIS) {
        if (-not (Test-Path -LiteralPath $env:HWCOCKPIT_MAKENSIS -PathType Leaf)) {
            throw "HWCOCKPIT_MAKENSIS names $env:HWCOCKPIT_MAKENSIS, but there is no file there."
        }
        $found = $env:HWCOCKPIT_MAKENSIS
    }
    elseif ($known = Get-Command makensis.exe -ErrorAction SilentlyContinue) {
        $found = $known.Source
    }
    elseif (Test-Path -LiteralPath (Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe') -PathType Leaf) {
        $found = Join-Path ${env:ProgramFiles(x86)} 'NSIS\makensis.exe'
    }
    else {
        throw ('makensis.exe cannot be found. The setup package needs NSIS 3.11 or newer: ' +
            'install it (https://nsis.sourceforge.io), put it on the path or ' +
            'set HWCOCKPIT_MAKENSIS to makensis.exe.')
    }
    $said = (& $found /VERSION | Out-String).Trim()
    if ($said -notmatch '^v(\d+)\.(\d+)') {
        throw "$found names no version that can be read: $said"
    }
    if ([version]"$($Matches[1]).$($Matches[2])" -lt [version]'3.11') {
        throw "$found is NSIS $said; the setup package needs 3.11 or newer."
    }
    Write-Host "NSIS $said ($found)"
    return $found
}

# Compiles one NSIS script, warnings as errors: a warning of makensis is mostly
# a string missing in one language or a file left out, and a package with
# either is not one to pass on.
function Invoke-MakeNsis {
    param(
        [Parameter(Mandatory)][string]$Path,
        [Parameter(Mandatory)][string[]]$Defines
    )
    # The scripts are UTF-8 without a byte order mark, which makensis would
    # otherwise read in the machine's ANSI code page - every umlaut of the
    # German words garbled.
    & $script:makensis /V2 /WX /INPUTCHARSET UTF8 @Defines $Path
    if ($LASTEXITCODE -ne 0) {
        throw "makensis failed for $(Split-Path -Leaf $Path) ($LASTEXITCODE)."
    }
}

$makensis = Find-MakeNsis

# The licence list the package carries as DEPENDENCY-LICENSES.txt
# (installer.nsi) follows from the dependencies, and nothing else notices
# when one changed and the list did not. Asked before the
# build, like NSIS above: a list that is not current stops the package in
# twenty seconds, not after the build. It needs cargo-about, and says how to
# install it where it is missing.
Write-Host 'Checking the list of third parties ...'
& (Join-Path $PSScriptRoot 'generate-notices.ps1') -Check

# The rewritten paths and their check, shared with the diagnostic bundle's
# build (ADR-0196): `build-paths.ps1` says why and how.
. (Join-Path $PSScriptRoot 'build-paths.ps1')

$triple = Get-HostTriple
Write-Host "Zielsystem: $triple"

# The paths of this machine stay on it (ADR-0196): the programs that are
# published and the symbols that are kept name no path under the building
# user's profile.
$buildPaths = Initialize-BuildPaths -Root $root -Triple $triple
$pathConfig = $buildPaths.Config

$programs = 'hwcockpit-ui', 'hwcockpitd', 'hwcockpit'

if (-not $SkipBuild) {
    Write-Host 'Building the window, the service and the command line (release) ...'
    # --locked. This one builds what is shipped, so it is the
    # call where resolving a newer dependency matters most.
    Invoke-WithBuildPaths -Paths $buildPaths -Build {
        & cargo build --release --locked --config $pathConfig -p hwcockpit-ui -p hwcockpitd -p hwcockpit
    }
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)." }
}

# The bundled PawnIO installer, checked against vendor\pawnio.txt and the
# service's minimum version rather than trusted (ADR-0013;
# `Assert-PawnIOSetup` in pawnio-setup.ps1, shared with build-diagnostic.ps1).
. (Join-Path $PSScriptRoot 'pawnio-setup.ps1')
Assert-PawnIOSetup -Root $root | Out-Null

# The debug symbols, kept and not shipped (ADR-0196). A backtrace that is
# taken without the PDB of the very build lists its frames as `<unknown>`; the
# PDB has to lie beside the program, under the name it was built with, when
# the backtrace is taken, and one of another build is refused (tried on
# 2026-10-24). So the three are packed here, from the run that built the
# programs, and the archive is kept with the release, not published
# (`docs\07-operations\release-process.md`).
#
# Two checks come first, the same as for the diagnostic bundle's service
# (`build-paths.ps1`, `Assert-BuildOutput`). Each PDB belongs to its program -
# one without the program's identifier is from another build, as after
# `-SkipBuild` when something else was built since. And no PDB and no program
# names a path under a user's profile, as plain text or as UTF-16: that is
# what the rewritten paths above are for, and here it shows whether they took.
# The programs are looked at as well, because they are the half that is
# published.
#
# Before the signatures: a signature is checked against the file it was
# made for, and nothing below changes a program.
Write-Host 'Collecting and checking the debug symbols ...'
$releaseDir = Join-Path $root 'target\release'
$symbolFiles = foreach ($built in $programs) {
    Assert-BuildOutput -Program (Join-Path $releaseDir "$built.exe") `
        -OtherBuild 'Call without -SkipBuild.' `
        -NotPassedOn 'Neither the programs nor the symbols archive may be passed on like this.'
}

# The product's name and the window's version, as the package was named by.
$manifest = Get-Content (Join-Path $root 'crates\hwcockpit-ui\Cargo.toml') -Raw
if ($manifest -notmatch '(?m)^version\s*=\s*"([^"]+)"') {
    throw 'The version in crates\hwcockpit-ui\Cargo.toml cannot be found.'
}
$version = $Matches[1]
$symbolsDir = Join-Path $root 'target\release\bundle\symbols'
New-Item -ItemType Directory -Force -Path $symbolsDir | Out-Null
$symbols = Join-Path $symbolsDir "HardwareCockpit_${version}_symbols.zip"
Compress-Archive -Path $symbolFiles -DestinationPath $symbols -CompressionLevel Optimal -Force
$symbolsDigest = (Get-FileHash $symbols -Algorithm SHA256).Hash.ToLower()
# The format `sha256sum -c` reads: digest, two spaces, file name.
[IO.File]::WriteAllText("$symbols.sha256", "$symbolsDigest  $(Split-Path -Leaf $symbols)`n", [Text.UTF8Encoding]::new($false))

if ($Thumbprint) {
    Write-Host 'Signing the window, the service and the command line ...'
    foreach ($built in $programs) { Set-Signature (Join-Path $releaseDir "$built.exe") }
}

$windows = Join-Path $root 'crates\hwcockpit-ui\windows'
$bundle = Join-Path $root 'target\release\bundle\nsis'
New-Item -ItemType Directory -Force -Path $bundle | Out-Null

# The name the start menu's shortcut carries for notifications (ADR-0219).
# Windows shows the window's notifications only under an AppUserModelID a
# shortcut in the start menu carries, and NSIS has no command that writes one:
# installer.nsi sets it through the link's property store (shortcut.nsh), and
# a mistake there would show nowhere but in notifications that never appear.
# So the same code writes a probe shortcut here - shortcut-probe.nsi, run as
# whoever builds, without elevation - and the shell reads the name back from
# the file, to be the window's own (`APP_ID` in
# crates\hwcockpit-ui\src\notify.rs). The same shortcut names the COM class a
# press in the notification centre reaches (ADR-0245), read back as
# well, to be the class the window registers (`CLSID_TEXT` in
# crates\hwcockpit-platform\src\desktop\activator.rs). Nothing is installed
# for it, and no class is registered.
Write-Host 'Checking the name of the shortcut for notifications ...'
$notify = Get-Content (Join-Path $root 'crates\hwcockpit-ui\src\notify.rs') -Raw
if ($notify -notmatch 'pub\(crate\) const APP_ID: &str = "([^"]+)";') {
    throw 'APP_ID not found in crates\hwcockpit-ui\src\notify.rs.'
}
$appId = $Matches[1]
$activator = Get-Content (Join-Path $root 'crates\hwcockpit-platform\src\desktop\activator.rs') -Raw
if ($activator -notmatch 'pub const CLSID_TEXT: &str = "(\{[0-9A-F-]+\})";') {
    throw 'CLSID_TEXT not found in crates\hwcockpit-platform\src\desktop\activator.rs.'
}
$clsid = $Matches[1]
$probeDir = Join-Path $bundle 'probe'
if (Test-Path $probeDir) { Remove-Item -Recurse -Force $probeDir }
New-Item -ItemType Directory -Force -Path $probeDir | Out-Null
$probe = Join-Path $probeDir 'shortcut-probe.exe'
Invoke-MakeNsis -Path (Join-Path $windows 'shortcut-probe.nsi') -Defines @("/DOUTFILE=$probe")
$ran = Start-Process -FilePath $probe -Wait -PassThru
$link = Join-Path $probeDir 'probe.lnk'
if ($ran.ExitCode -ne 0 -or -not (Test-Path $link)) {
    throw "The trial shortcut could not be written or named (code $($ran.ExitCode))."
}
$item = (New-Object -ComObject Shell.Application).NameSpace($probeDir).ParseName('probe.lnk')
$named = $item.ExtendedProperty('System.AppUserModel.ID')
if ($named -ne $appId) {
    throw "The shortcut carries `"$named`" instead of `"$appId`": Windows would not show the window's notifications."
}
# A CLSID, which the shell hands over as its text; compared without the
# braces and without regard to case.
$class = "$($item.ExtendedProperty('System.AppUserModel.ToastActivatorCLSID'))"
if ($class.Trim('{}') -ne $clsid.Trim('{}')) {
    throw "The shortcut names the class `"$class`" instead of `"$clsid`": a click on a notification in the notification centre would not reach HardwareCockpit."
}
Remove-Item -Recurse -Force $probeDir
Write-Host "  System.AppUserModel.ID = $named"
Write-Host "  System.AppUserModel.ToastActivatorCLSID = $class"

# The setup package (ADR-0219). The version is the window's, passed in, so the
# package cannot be named differently from what it carries; Windows' version
# resource wants it as four numbers, without what follows a `-` or `+`.
$numbers = @(($version -split '[-+]')[0].Split('.') | ForEach-Object { [int]$_ })
while ($numbers.Count -lt 4) { $numbers += 0 }
$setup = Join-Path $bundle "HardwareCockpit_${version}_x64-setup.exe"
$defines = @(
    "/DVERSION=$version",
    "/DVERSION_FILE=$($numbers[0..3] -join '.')",
    "/DPROGRAMS=$releaseDir",
    "/DOUTFILE=$setup"
)
# The uninstaller inside is signed while the package is compiled - nothing
# reaches it afterwards (`!uninstfinalize` in installer.nsi).
if ($Thumbprint) {
    if (-not $script:signTool) { $script:signTool = Find-SignTool }
    $defines += "/DSIGNTOOL=$script:signTool", "/DTHUMBPRINT=$Thumbprint", "/DTIMESTAMP=$signTimestamp"
}
# A signed release checks the uninstaller's signature as well, and once
# packed it is out of reach. So makensis leaves a copy of it here, taken after
# it was signed (`UNINSTALLER_COPY` in installer.nsi), and the copy is checked
# below like every other file. A folder of its own, emptied first, so that a
# copy from an earlier run can never stand in for this one's. Nothing to check
# where nothing was signed (ADR-0274).
if ($Release -and $Thumbprint) {
    $uninstallerDir = Join-Path $bundle 'uninstaller'
    if (Test-Path -LiteralPath $uninstallerDir) { Remove-Item -Recurse -Force -LiteralPath $uninstallerDir }
    New-Item -ItemType Directory -Force -Path $uninstallerDir | Out-Null
    $uninstallerCopy = Join-Path $uninstallerDir 'uninstall.exe'
    $defines += "/DUNINSTALLER_COPY=$uninstallerCopy"
}
Write-Host 'Building the setup package ...'
Invoke-MakeNsis -Path (Join-Path $windows 'installer.nsi') -Defines $defines
Set-Signature $setup

# A signed release checks what it signed before SHA256SUMS vouches for it:
# the three programs, the package, and the copy of the uninstaller packed
# inside it.
if ($Release -and $Thumbprint) {
    Write-Host 'Checking the signatures ...'
    foreach ($built in $programs) { Assert-Signature (Join-Path $releaseDir "$built.exe") }
    Assert-Signature $setup
    if (-not (Test-Path -LiteralPath $uninstallerCopy -PathType Leaf)) {
        throw "makensis left no copy of the uninstaller ($uninstallerCopy); its signature could not be checked."
    }
    Assert-Signature $uninstallerCopy
    Remove-Item -Recurse -Force -LiteralPath $uninstallerDir
}

# The list of what is in the programs, beside the package (ADR-0227),
# written by its own script from what Cargo says. Run under PowerShell 7,
# which that script needs, whatever runs this one.
Write-Host 'Writing the bill of materials ...'
$sbom = Join-Path $bundle "HardwareCockpit_${version}_sbom.cdx.json"
& pwsh -NoProfile -File (Join-Path $PSScriptRoot 'write-sbom.ps1') -Path $sbom -Version $version -Triple $triple
if ($LASTEXITCODE -ne 0) { throw "write-sbom.ps1 failed ($LASTEXITCODE)." }

# After the signature, which changes the file. The format `sha256sum -c`
# reads, one line per file published.
$setupDigest = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
$sbomDigest = (Get-FileHash $sbom -Algorithm SHA256).Hash.ToLower()
$sums = "$setupDigest  $(Split-Path -Leaf $setup)`n$sbomDigest  $(Split-Path -Leaf $sbom)`n"

# The advisories a release let through, beside the package and named in
# SHA256SUMS (ADR-0261): whoever checks the package sees what
# was let through, why, and until when. Nothing is written where nothing was.
if ($Release) {
    $sums += Write-AdvisoryRecord -Held $heldExceptions -Path (Join-Path $bundle "HardwareCockpit_${version}_advisory-exceptions.txt")
}
[IO.File]::WriteAllText((Join-Path $bundle 'SHA256SUMS'), $sums, [Text.UTF8Encoding]::new($false))

Write-Host ''
Write-Host "Done: $(($programs | ForEach-Object { "$_.exe" }) -join ', ') in $releaseDir"
Write-Host "Paket:   $setup"
Write-Host "         $([math]::Round((Get-Item $setup).Length / 1MB, 1)) MB, SHA-256 $setupDigest (SHA256SUMS beside it)"
Write-Host "List:    $sbom"
Write-Host "Symbols: $symbols"
Write-Host "         SHA-256 $symbolsDigest - not to be shipped; kept with the release, not published."
if ($Thumbprint) {
    Write-Host "Signed with certificate $Thumbprint, timestamp from $signTimestamp."
}
if ($Release -and $Thumbprint) {
    Write-Host "Release from commit $commit, all signatures checked."
}
elseif ($Release) {
    Write-Host "Release from commit $commit, not signed (ADR-0274)."
}
if (-not $Thumbprint) {
    Write-Host ''
    Write-Host 'WARNING: These programs and the package are not signed.' -ForegroundColor Yellow
    Write-Host 'SmartScreen warns about an unknown publisher, and an alteration on the'
    Write-Host 'way shows only by a comparison with SHA256SUMS from where the package'
    Write-Host 'was published. Sign with -Thumbprint <SHA-1> or'
    Write-Host 'HWCOCKPIT_SIGN_THUMBPRINT.'
}
