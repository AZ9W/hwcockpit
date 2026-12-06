# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Measures how late small pieces of work are while the machine is busy, and
# what the service's own log says of the same stretch (ADR-0140, ADR-0141;
# what it found on the notebook: `docs/03-hardware/cpu.md`, section
# "Per core", "Late on a machine out of memory").
#
#   .\scripts\measure.ps1                       # priorities, 540 s, no load of its own
#   .\scripts\measure.ps1 -What stalls          # the raw data about slow bindings
#   .\scripts\measure.ps1 -What none            # the service's log alone, after 540 s
#
# Not part of `test.ps1` and not a test: nothing here passes or fails. It
# needs no elevation and opens no driver; it drives no fan.
#
# # What it measures
#
# - `priorities` (`scripts\measure\Priorities.cs`): a timed wait, the query
#   for the loads, the query for the network interfaces and a sweep that
#   binds to every core in turn - each once a second, at the thread
#   priorities normal, above normal and highest at the same time. Says what
#   a step of priority does for each.
# - `stalls` (`scripts\measure\Stalls.cs`): every binding to a processor
#   that took longer than half a second, what every processor spent its
#   time on, and every thread that was busy, as four files of raw data in
#   `-Out`.
#
# # The load
#
# None of its own; a load is started beside this by hand.
#
# # The service's log
#
# Read afterwards for the stretch, where the file can be read: how often
# the emergency rule lost its source, and the passes of each reader that
# outlived a second. The lines for passes between one and three seconds are
# written at the level "Info" only (`hwcockpit log-level info`).

param(
    [ValidateSet('priorities', 'stalls', 'none')]
    [string]$What = 'priorities',
    [int]$Seconds = 540,
    [string]$Out = (Join-Path ([IO.Path]::GetTempPath()) ("hwcockpit-measure-" + (Get-Date -Format 'yyyyMMdd-HHmmss')))
)

$ErrorActionPreference = 'Stop'
$sources = Join-Path $PSScriptRoot 'measure'
New-Item -ItemType Directory -Force $Out | Out-Null

$began = (Get-Date).ToUniversalTime()
Write-Host ("Start {0} UTC, results in {1}" -f $began.ToString('HH:mm:ss'), $Out)

$probe = $null
if ($What -ne 'none') {
    $probe = Start-Job -ArgumentList $sources, $Out, $Seconds, $What -ScriptBlock {
        param($sources, $out, $seconds, $what)
        if ($what -eq 'priorities') {
            Add-Type -Path (Join-Path $sources 'Priorities.cs')
            [Priorities]::Run((Join-Path $out 'stop.flag'), $seconds)
        } else {
            Add-Type -Path (Join-Path $sources 'Stalls.cs')
            [Stalls]::Run($out, $seconds, 500)
        }
    }
}

if ($probe) {
    $probe | Wait-Job | Out-Null
    $said = Receive-Job $probe
    $said | Set-Content (Join-Path $Out 'result.txt')
    Write-Host ''
    $said | ForEach-Object { Write-Host $_ }
} else {
    # Nothing measured: the stretch the log is read for lasts as long as asked.
    Start-Sleep -Seconds $Seconds
}
$ended = (Get-Date).ToUniversalTime()

# The service's own account of the stretch. One file per day, named by the
# day in UTC; a stretch across midnight is read from both.
$logs = $began.Date, $ended.Date | Select-Object -Unique | ForEach-Object {
    Join-Path $env:ProgramData ("HardwareCockpit\logs\hwcockpitd.{0}.log" -f $_.ToString('yyyy-MM-dd'))
} | Where-Object { Test-Path $_ }

Write-Host ''
Write-Host ("Service log {0} to {1} UTC" -f $began.ToString('HH:mm:ss'), $ended.ToString('HH:mm:ss'))
if (-not $logs) {
    Write-Host '  no log file found - is the service running?'
    exit 0
}
$from = $began.ToString('yyyy-MM-ddTHH:mm:ss')
$to = $ended.ToString('yyyy-MM-ddTHH:mm:ss')
$lines = @($logs | ForEach-Object { Get-Content $_ } | Where-Object { $_ -ge $from -and $_ -lt $to })
Write-Host ("  Lines: {0}; 'lost its source': {1}" -f $lines.Count, @($lines | Select-String -SimpleMatch 'lost its source').Count)
$slow = $lines | Select-String -Pattern 'took longer than' | ForEach-Object {
    if ($_.Line -match 'backend="([^"]+)" took_ms=(\d+)') { [pscustomobject]@{ who = $Matches[1]; ms = [int]$Matches[2] } }
}
if (-not $slow) {
    Write-Host '  no pass over one second reported (level "Info" set?)'
}
$slow | Group-Object who | Sort-Object Name | ForEach-Object {
    $ms = $_.Group.ms
    Write-Host ("  {0,-16} over 1 s: {1,-4} over 3 s: {2,-4} longest {3} ms" -f $_.Name, $ms.Count,
        @($ms | Where-Object { $_ -gt 3000 }).Count, ($ms | Measure-Object -Maximum).Maximum)
}
