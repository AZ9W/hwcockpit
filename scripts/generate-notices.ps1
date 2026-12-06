# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Writes docs\08-legal\third-party.md - the licences of everything HardwareCockpit
# links in.
#
#   .\scripts\generate-notices.ps1                  writes the document
#   .\scripts\generate-notices.ps1 -Check           only asks whether it is current
#
# `cargo about` reads the crates, driven by about.toml and about.hbs. Every
# program HardwareCockpit ships is built by Cargo, the window included (ADR-0218).
#
# The licence policy lives in about.toml, in one list: `cargo about` refuses a
# crate outside it. `cargo deny` applies the same list to the crates a second
# time, at build time, from deny.toml.
#
# The file this writes is never edited by hand (AGENTS.md). What is written by
# hand is THIRD-PARTY-NOTICES in the root: the bundled foreign programs and the
# files whose logic was ported. That one names things a tool cannot know.

[CmdletBinding()]
param(
    # Compares instead of writing, and fails when the result differs from what
    # is committed. For the moment after a dependency changed and before anybody
    # remembered that the notices follow from it.
    [switch]$Check
)

$ErrorActionPreference = 'Stop'

$root = Split-Path -Parent $PSScriptRoot
$target = Join-Path $root 'docs\08-legal\third-party.md'

# One version of the tool, as CI pins each of its own:
# another version may write the list otherwise,
# and -Check would then fail on a list nobody changed - or a release would
# ship one written by a tool nobody chose.
$aboutVersion = '0.9.2'
if (-not (Get-Command cargo-about -ErrorAction SilentlyContinue)) {
    throw "cargo-about is missing. Run ""cargo install cargo-about --version $aboutVersion --locked --features cli"" once - without the feature cli it builds no command line."
}
$saidVersion = (& cargo about --version | Out-String).Trim() -replace '^cargo-about\s+', ''
if ($saidVersion -ne $aboutVersion) {
    Write-Warning "cargo-about is $saidVersion, pinned is $aboutVersion (""cargo install cargo-about --version $aboutVersion --locked --features cli"")."
}

$rustFile = Join-Path ([IO.Path]::GetTempPath()) "hwcockpit-about-$PID.md"
try {
    Write-Host 'Reading the Rust dependencies ...'
    # --workspace: every crate, not just the one in the working directory.
    # --fail:      a package with an unclear licence stops this, rather than
    #              quietly going missing from a document about licences.
    # --locked:    the same answer the build gets, or none.
    #
    # -m names the workspace manifest rather than letting cargo look upwards
    # from wherever this was called; about.toml is found next to it.
    & cargo about generate --workspace --fail --locked `
        -m (Join-Path $root 'Cargo.toml') (Join-Path $root 'about.hbs') -o $rustFile
    if ($LASTEXITCODE -ne 0) { throw "cargo about failed ($LASTEXITCODE)." }
    $rust = Get-Content -Raw -Encoding utf8 $rustFile
}
finally {
    Remove-Item $rustFile -ErrorAction SilentlyContinue
}

$header = "Status: Valid | Updated: $(Get-Date -Format 'yyyy-MM-dd')`n`n"

# The licence texts come out of foreign packages and bring whatever line endings
# were in fashion where they were written. Without this one line the file would
# carry both, and comparing it against what is in the repository would be a
# conversation about line endings instead of about licences.
$text = ($header + $rust) -replace "`r`n", "`n"

if ($Check) {
    if (-not (Test-Path $target)) { throw "$target is missing. Run the script without -Check." }
    # The date line changes daily and says nothing about the content; it would
    # otherwise be the only reason this check ever fails.
    $withoutDate = { param($s) ($s -split "`n" | Select-Object -Skip 1) -join "`n" }
    $now = & $withoutDate $text
    $committed = & $withoutDate ((Get-Content -Raw -Encoding utf8 $target) -replace "`r`n", "`n")
    if ($now -ne $committed) {
        throw "$target is out of date. Run the script without -Check and commit the result."
    }
    Write-Host 'The list of third parties is up to date.'
    return
}

[IO.File]::WriteAllText($target, $text, (New-Object Text.UTF8Encoding($false)))

Write-Host ''
Write-Host "Written: $target"
Write-Host ("  Crates: {0} lines" -f ($rust -split "`n").Count)
