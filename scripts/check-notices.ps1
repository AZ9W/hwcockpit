# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks that `THIRD-PARTY-NOTICES` lists every file whose header says it is
# ported, and no file that is gone (`docs/08-legal/licences.md`, "Ported
# portions").
#
#   .\scripts\check-notices.ps1
#
# The notices are written by hand: what a file is and which files of the
# template it comes from is said there in words a tool cannot write. What a
# tool can hold is the list itself - on 2026-11-28 it named seventeen files
# where forty-seven carried the mark, and one that had been moved.
#
# A file is ported where the comment at its top, before its first doc comment
# or its first line of code, carries one of the marks below. A source file is
# one git knows under `crates/` with one of the extensions the licence header
# check reads; the scripts port nothing, and one of them says in its comment
# what a ported file carries.
#
# A file is listed where a line of the notices is its path, indented by four
# spaces, alone or followed by a comma - the form of the lists "Files derived
# from ...".
#
# Runs as part of `test.ps1`. Exits non-zero and names each file that is
# marked and not listed, and each that is listed and not there.

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

$extensions = @('.rs', '.js', '.mjs', '.cjs', '.cs', '.ps1')
# How a header says so. The last two are the file that takes facts from
# Intel's descriptions and the one that carries the licence of the maps it
# operates on; both are listed, with what they are.
$marks = [regex]'(?i)contains (logic|data) ported from|^Ported from |^Follows LibreHardwareMonitor |^Facts taken from |ported from LibreHardwareMonitor'

Push-Location $root
try {
    $files = & git ls-files crates
} finally {
    Pop-Location
}

$marked = @()
foreach ($file in $files) {
    if ($extensions -notcontains [System.IO.Path]::GetExtension($file).ToLowerInvariant()) { continue }
    $path = Join-Path $root $file
    if (-not (Test-Path -LiteralPath $path)) { continue }
    $head = @()
    foreach ($line in [System.IO.File]::ReadLines($path)) {
        $line = $line.TrimStart([char]0xFEFF)
        if ($line.StartsWith('//!') -or $line.StartsWith('///')) { break }
        if ($line.StartsWith('//')) { $head += $line.Substring(2).Trim(); continue }
        if ($line.StartsWith('#') -and -not $line.StartsWith('#!') -and -not $line.StartsWith('#[')) {
            $head += $line.Substring(1).Trim(); continue
        }
        if ($line.Trim() -eq '') { continue }
        break
    }
    foreach ($line in $head) {
        if ($marks.IsMatch($line)) { $marked += $file; break }
    }
}

$notices = [System.IO.File]::ReadAllText((Join-Path $root 'THIRD-PARTY-NOTICES'))
$listed = [regex]::Matches($notices, '(?m)^ {4}(crates/[^\s,]+),?\r?$') |
    ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique

$unlisted = @($marked | Where-Object { $listed -notcontains $_ })
$gone = @($listed | Where-Object { -not (Test-Path -LiteralPath (Join-Path $root $_)) })

$failed = $false
if ($unlisted.Count -gt 0) {
    Write-Host ('Marked as ported, but not listed in THIRD-PARTY-NOTICES, {0} files:' -f $unlisted.Count) -ForegroundColor Red
    foreach ($file in $unlisted) { Write-Host "  $file" }
    $failed = $true
}
if ($gone.Count -gt 0) {
    Write-Host ('Listed in THIRD-PARTY-NOTICES, but no longer present, {0} files:' -f $gone.Count) -ForegroundColor Red
    foreach ($file in $gone) { Write-Host "  $file" }
    $failed = $true
}
if ($failed) { exit 1 }

Write-Host ('Third-party notices: {0} ported files, all listed; {1} entries, all present.' -f $marked.Count, $listed.Count)
exit 0
