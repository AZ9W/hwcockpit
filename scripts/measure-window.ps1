# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Measures what the open window costs the machine while nobody touches it:
# processor time, graphics engine time, memory and wake-ups, once visible and
# once minimised (NF-004). `measure.ps1` is the service's
# counterpart.
#
#   .\scripts\measure-window.ps1                     # builds, then 60 s each
#   .\scripts\measure-window.ps1 -SkipBuild          # the program built last time
#   .\scripts\measure-window.ps1 -Seconds 300 -Mock '--mock-cpu=amd'
#
# Not part of `test.ps1` and not a test: nothing here passes or fails. It
# needs no elevation and no service, and drives no fan.
#
# # What it runs
#
# The window against its made-up service (`--mock`, `crates/hwcockpit-ui/src/mock.rs`):
# every page with live readings, the same every time, and no service needed.
# A release build, since that is what ships - but the shipped build has no
# `mock`, so this one is built with the feature into a target directory of
# its own (`target\measure-window`), and the release build in
# `target\release` stays the one that is packed.
#
# A window run with `--mock` keeps its preferences (`ui.json`) and its log in
# a folder of the made-up service's own under the temporary folder,
# `HardwareCockpit-mock`, and leaves the user's alone (`own_folder` in
# `crates/hwcockpit-ui/src/mock.rs`). That folder is kept from run to run, so
# the window here runs with `TEMP` and `TMP` pointed at a folder of this run:
# every measurement opens as the first did, at the size, zoom and page of a
# window that never ran - and not where the last run left it. The log stays
# there afterwards, at the level "warn" but for the window's application
# module at "info": its line "renderer" says which backend and which adapter
# drew.
#
# # What it measures
#
# After `-Settle` seconds for the window to open and its pages to fill, then
# over `-Seconds`, once with the window visible and once minimised:
#
# - processor time, as a share of one core (`TotalProcessorTime`);
# - graphics engine time, as a share of the busiest engine type
#   (`Win32_PerfRawData_GPUPerformanceCounters_GPUEngine`, the counters the
#   Task Manager shows; `-` where the drawing is the processor's);
# - context switches of the process's threads per second, the count of how
#   often one of its threads was woken and got a core
#   (`Win32_PerfRawData_PerfProc_Thread`; a thread that ended within the
#   stretch is not counted);
# - the private working set and the working set at the end of the stretch,
#   in MB (`Win32_PerfRawData_PerfProc_Process`; the private one is the
#   figure ADR-0218 and the info page give).
#
# The window is minimised by `ShowWindow`, as its title bar's button does.
# Every counter is one Windows keeps anyway; nothing is installed for it.

param(
    [int]$Seconds = 60,
    [int]$Settle = 15,
    [switch]$SkipBuild,
    [string[]]$Mock = @(),
    [string]$TargetDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'target\measure-window')
)

$ErrorActionPreference = 'Stop'

if (-not $SkipBuild) {
    Write-Host 'Building the window (release, with mock) ...'
    & cargo build --release --locked -p hwcockpit-ui --features mock --target-dir $TargetDir
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed ($LASTEXITCODE)." }
}
$program = Join-Path $TargetDir 'release\hwcockpit-ui.exe'
if (-not (Test-Path $program)) { throw "$program is missing. Call without -SkipBuild." }

Add-Type -Namespace HardwareCockpitMeasure -Name Window -MemberDefinition @'
[DllImport("user32.dll")]
public static extern bool ShowWindow(System.IntPtr window, int command);
'@

# One reading of everything the table shows, at one instant.
function Get-Reading {
    param([Diagnostics.Process]$Process)
    $Process.Refresh()
    $id = $Process.Id
    $threads = @(Get-CimInstance Win32_PerfRawData_PerfProc_Thread -Filter "IDProcess = $id")
    $memory = Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter "IDProcess = $id" | Select-Object -First 1
    $engines = @{}
    Get-CimInstance Win32_PerfRawData_GPUPerformanceCounters_GPUEngine -Filter "Name LIKE 'pid_$($id)_%'" -ErrorAction SilentlyContinue |
        ForEach-Object { $engines[$_.Name] = $_ }
    [pscustomobject]@{
        Ticks     = [Diagnostics.Stopwatch]::GetTimestamp()
        Processor = $Process.TotalProcessorTime
        Switches  = [double]($threads | Measure-Object ContextSwitchesPersec -Sum).Sum
        Private   = [double]$memory.WorkingSetPrivate
        Working   = [double]$memory.WorkingSet
        Engines   = $engines
    }
}

# The share of the busiest engine type between two readings. An engine's
# counter is its running time in 100 ns, beside a timestamp of the same unit;
# the engines of one type (`engtype_3D`, `engtype_Copy` ...) are added up, as
# the Task Manager does.
function Get-EngineShare {
    param($Before, $After)
    $byType = @{}
    foreach ($name in $After.Engines.Keys) {
        $earlier = $Before.Engines[$name]
        if (-not $earlier) { continue }
        $later = $After.Engines[$name]
        $span = [double]$later.Timestamp_Sys100NS - [double]$earlier.Timestamp_Sys100NS
        if ($span -le 0) { continue }
        $share = ([double]$later.UtilizationPercentage - [double]$earlier.UtilizationPercentage) / $span
        $type = if ($name -match 'engtype_(.*)$') { $Matches[1] } else { $name }
        $byType[$type] = $byType[$type] + $share
    }
    if ($byType.Count -eq 0) { return $null }
    $busiest = $byType.GetEnumerator() | Sort-Object Value -Descending | Select-Object -First 1
    [pscustomobject]@{ Type = $busiest.Key; Share = $busiest.Value }
}

function Measure-Stretch {
    param([Diagnostics.Process]$Process, [string]$Name)
    Write-Host ("  {0}: {1} s ..." -f $Name, $Seconds)
    $before = Get-Reading $Process
    Start-Sleep -Seconds $Seconds
    $after = Get-Reading $Process
    if ($Process.HasExited) { throw "The window exited during the measurement (code $($Process.ExitCode))." }
    $elapsed = ($after.Ticks - $before.Ticks) / [Diagnostics.Stopwatch]::Frequency
    $engine = Get-EngineShare $before $after
    [pscustomobject]@{
        State              = $Name
        'CPU %'            = [math]::Round(100 * ($after.Processor - $before.Processor).TotalSeconds / $elapsed, 2)
        'GPU %'            = if ($engine) { [math]::Round(100 * $engine.Share, 2) } else { '-' }
        'GPU engine'       = if ($engine) { $engine.Type } else { '-' }
        'Switches/s'       = [math]::Round(($after.Switches - $before.Switches) / $elapsed, 1)
        'Private MB'       = [math]::Round($after.Private / 1MB, 1)
        'Working set MB'   = [math]::Round($after.Working / 1MB, 1)
    }
}

$folder = Join-Path ([IO.Path]::GetTempPath()) ("hwcockpit-measure-window-" + (Get-Date -Format 'yyyyMMdd-HHmmss'))
New-Item -ItemType Directory -Force $folder | Out-Null
# Where the window keeps its own files with `--mock` under that temporary
# folder (`OWN_FOLDER` in crates/hwcockpit-ui/src/mock.rs).
$local = Join-Path $folder 'HardwareCockpit-mock'

$start = New-Object Diagnostics.ProcessStartInfo $program
$start.UseShellExecute = $false
$start.ArgumentList.Add('--mock')
foreach ($argument in $Mock) { $start.ArgumentList.Add($argument) }
$start.Environment['TEMP'] = $folder
$start.Environment['TMP'] = $folder
# The log keeps warnings only, by default; the line that names the renderer
# is an information. Only that module's, so that the log writes no more than
# that while the stretch is measured (`filter` in crates/hwcockpit-ui/src/logging.rs).
$start.Environment['HWCOCKPIT_LOG'] = 'warn,hwcockpit_ui::app=info'

Write-Host ("Window: {0} --mock {1}" -f $program, ($Mock -join ' '))
Write-Host ("Folder of the run: {0}" -f $folder)
$process = [Diagnostics.Process]::Start($start)
$rows = @()
try {
    Start-Sleep -Seconds $Settle
    $process.Refresh()
    $window = $process.MainWindowHandle
    if ($process.HasExited) { throw "The window exited (code $($process.ExitCode)); its log is in $local." }
    if ($window -eq [IntPtr]::Zero) { throw "After $Settle s no window is open; its log is in $local." }

    $rows += Measure-Stretch $process 'sichtbar'

    # 6 is SW_MINIMIZE.
    [HardwareCockpitMeasure.Window]::ShowWindow($window, 6) | Out-Null
    Start-Sleep -Seconds $Settle
    $rows += Measure-Stretch $process 'minimiert'
}
finally {
    if (-not $process.HasExited) {
        $process.CloseMainWindow() | Out-Null
        if (-not $process.WaitForExit(5000)) { $process.Kill() }
    }
}

Write-Host ''
$rows | Format-Table -AutoSize | Out-String | Write-Host

# Which backend drew, as the window's own log says.
$said = Get-ChildItem $local -Recurse -Filter '*.log' -ErrorAction SilentlyContinue |
    Select-String -SimpleMatch ' renderer' | Select-Object -Last 1
if ($said) {
    $line = $said.Line
    $backend = if ($line -match 'backend=(\S+)') { $Matches[1] } else { '?' }
    $adapter = if ($line -match 'adapter=(.+?) driver=') { $Matches[1] } else { '?' }
    Write-Host ("Drawn with {0} on {1}" -f $backend, $adapter)
}
else {
    Write-Host ("No line 'renderer' in the log under {0}" -f $local)
}
