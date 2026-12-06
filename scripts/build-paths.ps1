# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# The rewritten paths of a build that goes to others, and the check that they
# took (ADR-0196). Not called on its own: dot-sourced by the scripts that build
# such a program, so that they rewrite and check with the same code.
#
#   . (Join-Path $PSScriptRoot 'build-paths.ps1')
#   $paths = Initialize-BuildPaths -Root $root -Triple (Get-HostTriple)
#   Invoke-WithBuildPaths -Paths $paths { & cargo build --release --config $paths.Config ... }
#   $pdb = Assert-BuildOutput -Program <path to the .exe>
#
# Used by `build-installer.ps1` (the programs and their symbols) and
# `build-diagnostic.ps1` (the service of the diagnostic bundle).
#
# The paths of this machine stay on it. A program and its PDB name the files
# they were compiled from - in a panic's location, in the line tables, in the
# linker's own record - and left alone those are the working tree's path and
# the cargo registry's, which lies under the building user's profile and so
# carries that user's name: into a program that is passed on, and into
# symbols that are kept.
#
# So such a build gets `--remap-path-prefix`: the working tree becomes
# `hwcockpit`, the cargo home `cargo`, the toolchain `rust`. The paths are read
# on this machine at run time and written into a file under `target`, never
# into a checked-in configuration, which would carry exactly what this is
# meant to keep out.
#
# Handed over with `--config`, not with `RUSTFLAGS`. The variable replaces the
# `rustflags` of `.cargo/config.toml` instead of adding to them, and those
# carry `+crt-static`, without which a fresh Windows does not start the
# programs at all; an array from `--config` is appended to the one in the file
# (tried on 2026-10-24). It also keeps a path with a space in it whole, which
# `RUSTFLAGS` splits. A `RUSTFLAGS` already set would displace both, so it is
# refused rather than quietly built around.
#
# What rustc does not rewrite is what rustc does not write. The linker records
# in the PDB the objects and libraries it was handed and its own command line,
# and they name the toolchain's folder - the standard library's `.rlib`s and
# its `.natvis` files - and the cargo home, where `windows_x86_64_msvc` hands
# the linker its import library as a search path. So both are handed over
# through junctions under `target`: rustc gets the toolchain as `--sysroot`,
# cargo its home as `CARGO_HOME`, and the linker names the junctions. The
# linker also records a temporary file of its own under its name in `%TEMP%`,
# under the profile as well, so for the builds `TMP` and `TEMP` point under
# `target` too. Each of these was found in a PDB on 2026-10-24.
#
# The working tree itself is named by the linker as it is. A tree under a
# profile therefore still fails the check after the build, which is what the
# check is for.

# The rewritten paths are written for the target triple. Read it rather
# than write it, so a machine that builds for something else does not
# silently get the wrong file.
function Get-HostTriple {
    $triple = (& rustc -vV | Select-String '^host: ').ToString().Split(' ')[1]
    if ($LASTEXITCODE -ne 0 -or -not $triple) { throw "rustc -vV failed ($LASTEXITCODE)." }
    return $triple
}

# A junction under `target`, made again when what it points to has moved on -
# a newer toolchain, another cargo home. Deleting a junction this way takes the
# link away and leaves the folder it points to where it is.
function Set-BuildJunction {
    param([Parameter(Mandatory)][string]$Path, [Parameter(Mandatory)][string]$Target)

    $link = Get-Item -Path $Path -Force -ErrorAction SilentlyContinue
    if ($link -and ($link.LinkType -ne 'Junction' -or "$($link.Target)" -ne $Target)) {
        [IO.Directory]::Delete($Path)
        $link = $null
    }
    if (-not $link) { New-Item -ItemType Junction -Path $Path -Target $Target | Out-Null }
}

# Prepares everything a build with rewritten paths needs, and says so in one
# line: the two junctions and the temporary folder under
# `target\build-paths`, and the cargo configuration that rewrites the paths,
# `target\build-paths\rustflags.toml`. Written again on every call, because
# the toolchain or the cargo home may have moved since.
#
# Returns what the build is handed: `Config` for cargo's `--config`, and what
# `Invoke-WithBuildPaths` sets for the build's duration.
function Initialize-BuildPaths {
    param(
        [Parameter(Mandatory)][string]$Root,
        [Parameter(Mandatory)][string]$Triple
    )

    foreach ($displacing in 'RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS') {
        if ([Environment]::GetEnvironmentVariable($displacing)) {
            throw "$displacing is set. It displaces the rustflags from .cargo\config.toml and the rewritten paths; call without the variable."
        }
    }

    $work = Join-Path $Root 'target\build-paths'
    $temp = Join-Path $work 'tmp'
    New-Item -ItemType Directory -Force -Path $temp | Out-Null

    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }

    # Asked in the working tree, so that `rust-toolchain.toml` picks the
    # toolchain - the one that builds, and not whichever is the default.
    Push-Location $Root
    try { $sysroot = "$(& rustc --print sysroot)".Trim() }
    finally { Pop-Location }
    if ($LASTEXITCODE -ne 0 -or -not $sysroot) { throw "rustc --print sysroot failed ($LASTEXITCODE)." }

    $sysrootLink = Join-Path $work 'rust'
    $cargoLink = Join-Path $work 'cargo'
    Set-BuildJunction -Path $sysrootLink -Target $sysroot
    Set-BuildJunction -Path $cargoLink -Target $cargoHome

    # TOML basic strings: a backslash doubled, and a Windows path has no quote.
    # The two junctions come after the working tree they lie in, because where
    # two prefixes match, rustc takes the one named last (tried on 2026-10-24).
    $rustflags = @(
        "--remap-path-prefix=$Root=hwcockpit"
        "--remap-path-prefix=$cargoHome=cargo"
        "--remap-path-prefix=$cargoLink=cargo"
        "--remap-path-prefix=$sysroot=rust"
        "--remap-path-prefix=$sysrootLink=rust"
        "--sysroot=$sysrootLink"
    ) | ForEach-Object { '"' + $_.Replace('\', '\\') + '"' }
    # Without a byte order mark, which Windows PowerShell's `utf8` would write.
    $config = Join-Path $work 'rustflags.toml'
    [IO.File]::WriteAllLines($config, [string[]]@(
            '# Written by scripts\build-paths.ps1 on every build that uses it (ADR-0196); not checked in.'
            "[target.$Triple]"
            "rustflags = [$($rustflags -join ', ')]"
        ), [Text.UTF8Encoding]::new($false))
    Write-Host 'Paths in the build: working tree -> hwcockpit, cargo home -> cargo, toolchain -> rust.'

    [PSCustomObject]@{ Config = $config; CargoHome = $cargoLink; Temp = $temp }
}

# Runs one build with the cargo home and the temporary folder under `target`,
# and gives the calling session its own back afterwards, whether the build
# succeeds or throws: a script's `$env:` changes outlive the script. Whether
# the build itself succeeded is left to the caller, in `$LASTEXITCODE`.
function Invoke-WithBuildPaths {
    param(
        [Parameter(Mandatory)][PSCustomObject]$Paths,
        [Parameter(Mandatory)][scriptblock]$Build
    )

    $saved = $env:CARGO_HOME, $env:TMP, $env:TEMP
    $env:CARGO_HOME = $Paths.CargoHome
    $env:TMP = $Paths.Temp
    $env:TEMP = $Paths.Temp
    try { & $Build }
    finally { $env:CARGO_HOME, $env:TMP, $env:TEMP = $saved }
}

$buildPathsLatin1 = [Text.Encoding]::GetEncoding(28591)
$buildPathsNeedles = @($env:USERPROFILE, '\Users\', '/Users/') | Where-Object { $_ } | Select-Object -Unique

# What a program records of its PDB: `RSDS`, a 16-byte identifier, a 4-byte
# age, the file name. Only the name, because rustc links with
# `/PDBALTPATH:%_PDB%`, and so the name is also what the PDB has to be
# called beside the installed program, whatever that program is called.
function Get-PdbReference {
    param([Parameter(Mandatory)][string]$Program)

    $text = $buildPathsLatin1.GetString([IO.File]::ReadAllBytes($Program))
    $found = [regex]::Match($text, 'RSDS(.{16}).{4}([^\x00\\/]+\.pdb)\x00', 'Singleline')
    if (-not $found.Success) { throw "$(Split-Path -Leaf $Program) names no PDB file." }
    [PSCustomObject]@{ Identifier = $found.Groups[1].Value; Name = $found.Groups[2].Value }
}

# The first place in the file that names a profile, with what follows it up
# to the end of that string, or nothing. Looked for as plain text and as
# UTF-16, because a file can keep a path as either.
function Find-ProfilePath {
    param([Parameter(Mandatory)][string]$Path)

    $bytes = [IO.File]::ReadAllBytes($Path)
    $texts = @(
        $buildPathsLatin1.GetString($bytes)
        [Text.Encoding]::Unicode.GetString($bytes)
        # UTF-16 that starts at an odd offset.
        [Text.Encoding]::Unicode.GetString($bytes, 1, $bytes.Length - 1)
    )
    foreach ($text in $texts) {
        foreach ($needle in $buildPathsNeedles) {
            $at = $text.IndexOf($needle, [StringComparison]::OrdinalIgnoreCase)
            if ($at -ge 0) {
                $end = $text.IndexOf([char]0, $at)
                if ($end -lt 0 -or $end - $at -gt 120) { $end = [Math]::Min($text.Length, $at + 120) }
                return $text.Substring($at, $end - $at)
            }
        }
    }
    return $null
}

# Checks a program that was built with the rewritten paths, and its PDB, and
# returns the PDB's path. Two checks: the PDB belongs to the program - the
# program names its PDB together with an identifier that the linker writes
# into both, and a PDB without the program's is from another build -, and
# neither of the two names a path under a user's profile. The program is the
# half that is passed on; the PDB is looked at as well, because it is kept
# and the program's check alone would not show whether the paths took.
#
# `-OtherBuild` and `-NotPassedOn` are the caller's own sentences after the
# check: what to do about a PDB of another build, and what may not be
# passed on now.
function Assert-BuildOutput {
    param(
        [Parameter(Mandatory)][string]$Program,
        [Parameter(Mandatory)][string]$OtherBuild,
        [Parameter(Mandatory)][string]$NotPassedOn
    )

    if (-not (Test-Path $Program)) { throw "$Program fehlt." }
    $built = Split-Path -Leaf $Program
    $reference = Get-PdbReference $Program
    $pdb = Join-Path (Split-Path -Parent $Program) $reference.Name
    if (-not (Test-Path $pdb)) { throw "$pdb fehlt, $built verweist darauf." }
    if (-not $buildPathsLatin1.GetString([IO.File]::ReadAllBytes($pdb)).Contains($reference.Identifier)) {
        throw "$($reference.Name) comes from another build than $built. $OtherBuild"
    }
    foreach ($file in $Program, $pdb) {
        $named = Find-ProfilePath $file
        if ($named) {
            throw "$(Split-Path -Leaf $file) still contains a path under a user profile: $named`n$NotPassedOn"
        }
    }
    Write-Host "  $built -> $($reference.Name): ok, no profile path."
    return $pdb
}
