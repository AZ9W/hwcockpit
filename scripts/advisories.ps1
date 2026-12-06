# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# What a release for others waits for (ADR-0261): no advisory `cargo deny`
# names that no dated exception lets through. For the setup package
# (build-installer.ps1) and the diagnostic bundle (build-diagnostic.ps1,
# decided on 2026-11-18), with one list of exceptions for both. Dot-sourced
# by them, which name the repository's root in `$root`:
#
#   . (Join-Path $PSScriptRoot 'advisories.ps1')
#   $heldExceptions = Assert-Advisories -Exceptions $advisoryExceptions -Days $advisoryExceptionDays

# The advisories a release lets through (ADR-0261), one entry each: the
# RUSTSEC number, the reason in a sentence, the day the entry was written and
# the last day it holds - at most 90 days after it was written. An entry past
# its last day is no exception, and the release refuses again. Kept here and
# not in deny.toml, so that CI keeps showing the advisory red.
# Empty while nothing is let through.
$advisoryExceptions = @(
    # @{ Id = 'RUSTSEC-2026-0000'; Reason = 'Why it still holds.'; Written = '2026-11-16'; Until = '2027-02-14' }
)

# How long an exception may hold at most, from the day it was written
# (ADR-0261).
$advisoryExceptionDays = 90

# The advisories, as CI asks for them, before a release builds anything
# (ADR-0261): `cargo deny check advisories` with deny.toml's settings, the
# exceptions above added as ignored for this run alone. The database is
# fetched afresh - a release that cannot fetch it refuses rather than check
# against an old copy. Returns the exceptions that held, for the record
# beside the package.
function Assert-Advisories {
    param([object[]]$Exceptions, [int]$Days)
    $today = [datetime]::Today
    $held = @()
    foreach ($exception in $Exceptions) {
        if ($exception.Id -notmatch '^RUSTSEC-\d{4}-\d{4}$') {
            throw "The exception '$($exception.Id)' names no RUSTSEC number (ADR-0261)."
        }
        if (-not "$($exception.Reason)".Trim()) {
            throw "The exception $($exception.Id) gives no reason (ADR-0261)."
        }
        $culture = [Globalization.CultureInfo]::InvariantCulture
        $written = [datetime]::MinValue
        $until = [datetime]::MinValue
        if (-not [datetime]::TryParseExact("$($exception.Written)", 'yyyy-MM-dd', $culture, 'None', [ref]$written) -or
            -not [datetime]::TryParseExact("$($exception.Until)", 'yyyy-MM-dd', $culture, 'None', [ref]$until)) {
            throw "The exception $($exception.Id) needs Written and Until as yyyy-MM-dd (ADR-0261)."
        }
        if (($until - $written).TotalDays -gt $Days) {
            throw "The exception $($exception.Id) holds longer than $Days days after the day it was written (ADR-0261)."
        }
        if ($until -lt $today) {
            throw "The exception $($exception.Id) held until $($exception.Until) and no longer does (ADR-0261)."
        }
        $held += $exception
    }

    $config = Join-Path $root 'deny.toml'
    if ($held.Count -gt 0) {
        # deny.toml with the exceptions as ignored, for this run alone, in
        # target\ - the tree itself stays as it is, and CI keeps its red.
        $ignored = ($held | ForEach-Object { "    `"$($_.Id)`"," }) -join "`n"
        $text = (Get-Content -LiteralPath $config -Raw) -replace '(?m)^\[advisories\]\r?\nversion = 2', "[advisories]`nversion = 2`nignore = [`n$ignored`n]"
        if ($text -notmatch 'ignore = \[') {
            throw 'deny.toml is no longer built so that the exceptions can be inserted ([advisories] with version = 2).'
        }
        $config = Join-Path $root 'target\advisories-for-the-release.toml'
        New-Item -ItemType Directory -Force -Path (Split-Path -Parent $config) | Out-Null
        [IO.File]::WriteAllText($config, $text, [Text.UTF8Encoding]::new($false))
    }
    Write-Host 'Checking the security advisories of the dependencies (cargo deny check advisories) ...'
    # To the host, not the pipeline: whatever a function leaves in the
    # pipeline is part of what it returns, and cargo deny's closing line
    # "advisories ok" would come back beside the exceptions that held and be
    # recorded as one of them.
    & cargo deny --locked --manifest-path (Join-Path $root 'Cargo.toml') --config $config check advisories | Out-Host
    if ($LASTEXITCODE -ne 0) {
        throw ('cargo deny reports security advisories: a release builds no package this way. ' +
            'Update the dependency, or enter a reasoned, time-limited exception in ' +
            '$advisoryExceptions in scripts\advisories.ps1 (ADR-0261).')
    }
    return , $held
}

# The advisories a release let through, in a file beside what it built
# (ADR-0261): whoever checks the package sees what was let
# through, why, and until when. Returns its line for SHA256SUMS; nothing is
# written, and nothing returned, where nothing was let through.
function Write-AdvisoryRecord {
    param([object[]]$Held, [Parameter(Mandatory)][string]$Path)
    if (-not $Held -or $Held.Count -eq 0) { return '' }
    $lines = $Held | ForEach-Object { "$($_.Id)  until $($_.Until)  (written $($_.Written)): $($_.Reason)" }
    [IO.File]::WriteAllText($Path, (($lines -join "`n") + "`n"), [Text.UTF8Encoding]::new($false))
    $digest = (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLower()
    return "$digest  $(Split-Path -Leaf $Path)`n"
}
