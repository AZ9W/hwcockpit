# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Writes the mainboard chips' table of docs\user-guide\compatibility.md
# (ADR-0290).
#
#   .\scripts\generate-compatibility.ps1            writes the table
#   .\scripts\generate-compatibility.ps1 -Check     only asks whether it is current
#
# # Why it is generated
#
# How far a register family is verified and what writing to it rests on are
# two values in the code, `LEVELS` in
# `crates\hwcockpit-hw\src\motherboard\superio.rs`, each row with the
# recordings it rests on. The user's list said the same by hand, and nothing
# held it to the code. Now the table is printed from the rows - the example
# `compatibility-table` of `hwcockpit-hw` - and put between two marker lines
# of the list. Everything outside the two lines stays by hand.
#
# # What it refuses
#
# An example that does not build or prints no table, and a list without
# exactly one pair of marker lines in the right order. Nothing is written
# then.
#
# # Output
#
# The list keeps its encoding (UTF-8 without BOM) and the line endings it
# has; the comparison is made with LF on both sides.

[CmdletBinding()]
param(
    # Compares instead of writing, and fails when the table differs from what
    # the list holds. Runs as part of `test.ps1`.
    [switch]$Check,

    # The repository to read. Defaults to the one this script lives in.
    [string]$Root = ''
)

$ErrorActionPreference = 'Stop'

# Set here rather than as the parameter's default: Windows PowerShell 5.1
# leaves `$PSScriptRoot` empty while it binds the parameters.
if (-not $Root) {
    $Root = Split-Path -Parent $PSScriptRoot
}

$target = Join-Path $Root 'docs\user-guide\compatibility.md'
$begin = '<!-- Generated: the table up to the next comment, by scripts/generate-compatibility.ps1 (ADR-0290). Not edited by hand. -->'
$end = '<!-- End of the generated table. -->'

# --- The table --------------------------------------------------------------

# `--locked` as everywhere else (`test.ps1`). Cargo's own lines go to the
# error stream and stay on the screen; the table is what is printed.
$ErrorActionPreference = 'Continue'
$printed = & cargo run --quiet --locked -p hwcockpit-hw --example compatibility-table --manifest-path (Join-Path $Root 'Cargo.toml')
$built = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($built -ne 0) {
    Write-Host 'Compatibility list: the example compatibility-table does not run, nothing written.' -ForegroundColor Red
    exit 1
}
$rows = @($printed | ForEach-Object { "$_".TrimEnd() } | Where-Object { $_ })
if ($rows.Count -lt 3 -or @($rows | Where-Object { -not $_.StartsWith('|') }).Count -gt 0) {
    Write-Host 'Compatibility list: the example compatibility-table printed no table, nothing written.' -ForegroundColor Red
    exit 1
}
$table = ($rows -join "`n")

# --- The list ---------------------------------------------------------------

if (-not (Test-Path -LiteralPath $target)) {
    Write-Host "Compatibility list: $target is missing." -ForegroundColor Red
    exit 1
}
$raw = [IO.File]::ReadAllText($target, [Text.UTF8Encoding]::new($false))
$crlf = $raw.Contains("`r`n")
$text = $raw -replace "`r`n", "`n"

$lines = $text -split "`n"
$first = @(0..($lines.Count - 1) | Where-Object { $lines[$_] -eq $begin })
$last = @(0..($lines.Count - 1) | Where-Object { $lines[$_] -eq $end })
if ($first.Count -ne 1 -or $last.Count -ne 1 -or $last[0] -le $first[0]) {
    Write-Host "Compatibility list: $target does not have exactly one pair of the two marker lines, nothing written." -ForegroundColor Red
    Write-Host "  $begin"
    Write-Host "  $end"
    exit 1
}

$before = $lines[0..$first[0]]
$after = $lines[$last[0]..($lines.Count - 1)]
$new = (@($before) + '' + $table + '' + @($after)) -join "`n"

# --- Write or compare -------------------------------------------------------

$families = $rows.Count - 2
if ($Check) {
    if ($new -ne $text) {
        Write-Host "Compatibility list: the table of the mainboard chips in $target is out of date. Run the script without -Check and commit the result." -ForegroundColor Red
        exit 1
    }
    Write-Host "Compatibility list: up to date, $families register families." -ForegroundColor Green
    exit 0
}

if ($new -eq $text) {
    Write-Host "Compatibility list: unchanged, $families register families."
    exit 0
}

if ($crlf) { $new = $new -replace "`n", "`r`n" }
[IO.File]::WriteAllText($target, $new, [Text.UTF8Encoding]::new($false))
Write-Host "Compatibility list written: $target ($families register families)."
