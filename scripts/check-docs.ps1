# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Checks that every repository path the prose cites actually exists.
#
#   .\scripts\check-docs.ps1
#
# # Why this exists
#
# ADR-0054 says documentation is not evidence: a statement about the system
# holds only if it names a place in the code or a test. That rule produced a
# lot of citations, and a citation is a second place to keep in step - when a
# file moves, the prose pointing at it goes quietly wrong and reads exactly as
# convincing as before.
#
# Most such statements are about behaviour and no script can catch those. But the
# cheapest half - a path that is simply not there any more - is arithmetic,
# and this does it.
#
# # What it does not check
#
# That the named symbol exists in the named file, and that the statement
# around it is true. A green run here means the citations point at files that
# exist, nothing further. Whoever changes code the documentation points at
# still pulls the documentation along in the same commit.

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# Where prose lives. Source files are in because doc comments cite paths too.
# Every document is in: the tree keeps no dated records, so every path a
# document cites is one that has to be true now.
$haystack = @(
    Get-ChildItem -Path (Join-Path $root 'docs') -Filter '*.md' -Recurse -File
    Get-ChildItem -Path $root -Filter '*.md' -File
    Get-ChildItem -Path (Join-Path $root 'crates') -Include '*.rs', '*.toml' -Recurse -File
)

# A citation is a backticked span that starts with one of the repository's own
# top-level directories and carries a forward slash. That prefix list is what
# keeps URLs, registry keys and Windows paths out.
$citation = '`((?:docs|crates|scripts|fixtures|\.github)/[^`]+)`'

# The same with the crate's own name in front, `hwcockpitd/src/ipc.rs`, which is
# how much of the prose cites a crate. It is checked under `crates/`; before,
# such a path escaped the check altogether.
$crateCitation = '`((?:hwcockpit[a-z-]*|hwcockpitd)/[^`]+)`'

$missing = @()
$checked = 0

foreach ($file in $haystack) {
    $lineNumber = 0
    foreach ($line in (Get-Content -LiteralPath $file.FullName -Encoding utf8)) {
        $lineNumber++
        $found = @(
            [regex]::Matches($line, $citation) | ForEach-Object { $_.Groups[1].Value }
            [regex]::Matches($line, $crateCitation) | ForEach-Object { 'crates/' + $_.Groups[1].Value }
        )
        foreach ($cited in $found) {

            # `file.rs:123` points at a line; the file is what exists.
            $cited = $cited -replace ':\d+(-\d+)?$', ''
            # Prose punctuation that ended up inside the backticks.
            $cited = $cited.TrimEnd(',', '.', ';', ')')

            # A path with a space in it is a sentence, not a citation.
            if ($cited -match '\s') { continue }
            # `docs/<topic>` and `crates/*/tests/` are templates, not places.
            if ($cited -match '[<*?]') { continue }

            $checked++
            if (-not (Test-Path -Path (Join-Path $root $cited))) {
                $here = [IO.Path]::GetRelativePath($root, $file.FullName)
                $missing += [pscustomobject]@{
                    Path   = $cited
                    Source = "${here}:${lineNumber}"
                }
            }
        }
    }
}

if ($missing.Count -eq 0) {
    Write-Host "Doc paths: $checked references checked, all present." -ForegroundColor Green
    exit 0
}

Write-Host ''
Write-Host "Doc paths: $($missing.Count) of $checked references point nowhere." -ForegroundColor Red
$missing | Sort-Object Path | Format-Table -AutoSize | Out-String -Width 200 | Write-Host
exit 1
