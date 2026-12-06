# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Writes the list of what goes into HardwareCockpit's three programs, as a CycloneDX
# 1.5 document in JSON (ADR-0227).
#
#   .\scripts\write-sbom.ps1 -Path <file.cdx.json> -Version <version> -Triple <target>
#
# `build-installer.ps1` calls it and puts the list beside the package, named
# in SHA256SUMS; it can be run by itself, and then writes nothing but the file
# it is given.
#
# Built from what Cargo already says, so that no tool is added for it: the
# crates come from `cargo metadata` for the target the programs are built for,
# with --locked, which is the answer the build gets; their SHA-256 from
# Cargo.lock, which is the digest of the crate as the registry served it and
# as Cargo checked it before building. What is listed is everything the
# window, the service and the command line reach through ordinary
# dependencies - not what only the tests or the build scripts use. Licences as
# each crate declares them; `docs\08-legal\third-party.md` is the list that
# has been checked (generate-notices.ps1).
#
# The same tree gives the same file, byte for byte: no time stamp, no random
# serial number, everything sorted. And no path of the building machine: a
# workspace crate is named by its name and version, never by the path Cargo
# knows it under (ADR-0196).
#
# Needs PowerShell 7 (`ConvertFrom-Json -AsHashtable`): Windows PowerShell 5.1
# refuses a document as long as `cargo metadata`'s.

#Requires -Version 7

[CmdletBinding()]
param(
    # The file to write.
    [Parameter(Mandatory)][string]$Path,
    # The version the package carries, the window's.
    [Parameter(Mandatory)][string]$Version,
    # The target the programs are built for, as `rustc -vV` names the host.
    [Parameter(Mandatory)][string]$Triple
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

# The three programs, by their package names.
$programs = 'hwcockpit-ui', 'hwcockpitd', 'hwcockpit'

$text = & cargo metadata --format-version 1 --locked --filter-platform $Triple `
    --manifest-path (Join-Path $root 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw "cargo metadata failed ($LASTEXITCODE)." }
$metadata = $text | ConvertFrom-Json -AsHashtable

$cargo = (& cargo --version) -replace '^cargo (\S+).*$', '$1'

# The digest of each crate from the registry, by name and version.
$checksums = @{}
$name = $null
$number = $null
foreach ($line in Get-Content (Join-Path $root 'Cargo.lock')) {
    if ($line -eq '[[package]]') {
        $name = $null
        $number = $null
    }
    elseif ($line -match '^name = "(.+)"$') { $name = $Matches[1] }
    elseif ($line -match '^version = "(.+)"$') { $number = $Matches[1] }
    elseif ($line -match '^checksum = "([0-9a-f]{64})"$') { $checksums["$name@$number"] = $Matches[1] }
}

$packages = @{}
foreach ($package in $metadata.packages) { $packages[$package.id] = $package }
$nodes = @{}
foreach ($node in $metadata.resolve.nodes) { $nodes[$node.id] = $node }
$members = @($metadata.workspace_members)

# The strings given, once each, in ordinal order: Sort-Object sorts by the
# machine's culture, and the file is to be the same on every machine.
function Get-Sorted([string[]]$Items) {
    if (-not $Items) { return }
    $once =[string[]]@([System.Collections.Generic.HashSet[string]]::new($Items))
    [Array]::Sort($once, [StringComparer]::Ordinal)
    $once
}

# What a package is called in the list.
function Get-Reference([string]$Id) {
    $package = $packages[$Id]
    return "$($package.name)@$($package.version)"
}

# The ordinary dependencies of a package: those with a kind of null in at
# least one of the ways it is depended on (`dev` and `build` are the others).
function Get-Ordinary([string]$Id) {
    foreach ($dependency in $nodes[$Id].deps) {
        if (@($dependency.dep_kinds | Where-Object { $null -eq $_.kind }).Count -gt 0) {
            $dependency.pkg
        }
    }
}

$roots = @($members | Where-Object { $packages[$_].name -in $programs })
if ($roots.Count -ne $programs.Count) {
    throw "cargo metadata does not name all three programs ($($programs -join ', '))."
}

# Everything the three reach.
$reached = [System.Collections.Generic.HashSet[string]]::new()
$queue = [System.Collections.Generic.Queue[string]]::new()
foreach ($id in $roots) { if ($reached.Add($id)) { $queue.Enqueue($id) } }
while ($queue.Count -gt 0) {
    foreach ($next in Get-Ordinary $queue.Dequeue()) {
        if ($reached.Add($next)) { $queue.Enqueue($next) }
    }
}

# Two packages of one name and version from different sources would share a
# reference; none such is in the lock file today, and a list that merged them
# would be wrong without saying so.
$references = @{}
foreach ($id in $reached) {
    $reference = Get-Reference $id
    if ($references.ContainsKey($reference)) {
        throw "Two packages are called $reference; the list could not tell them apart."
    }
    $references[$reference] = $id
}

$components = foreach ($reference in (Get-Sorted $references.Keys)) {
    $id = $references[$reference]
    $package = $packages[$id]
    $component = [ordered]@{
        type        = if ($package.name -in $programs) { 'application' } else { 'library' }
        'bom-ref'   = $reference
        name        = $package.name
        version     = $package.version
    }
    if ($package.license) {
        $component.licenses = @([ordered]@{ expression = $package.license })
    }
    # A workspace crate is HardwareCockpit's own and on no registry: no package URL
    # and no registry digest.
    if ($members -notcontains $id) {
        $component.purl = "pkg:cargo/$($package.name)@$($package.version)"
        $sum = $checksums[$reference]
        if (-not $sum) { throw "Cargo.lock names no checksum for $reference." }
        $component.hashes = @([ordered]@{ alg = 'SHA-256'; content = $sum })
    }
    $component
}

# What HardwareCockpit carries that is no crate:
# the PawnIO setup the package ships, with the version and digest
# crates\hwcockpit-ui\vendor\pawnio.txt pins it to, and the PawnIO modules
# built into hwcockpit-hw, each with the SHA-256 of the file as it lies in
# crates\hwcockpit-hw\modules - the bytes the service is built with. Their
# licence is the modules' own (LICENSE-LGPL-2.1.txt beside them); the
# setup's is PawnIO's, which pawnio.txt does not name, so none is said.
$pins = @{}
foreach ($line in Get-Content (Join-Path $root 'crates\hwcockpit-ui\vendor\pawnio.txt')) {
    if ($line -match '^(version|sha256|source)=(.+)$') { $pins[$Matches[1]] = $Matches[2] }
}
foreach ($key in 'version', 'sha256', 'source') {
    if (-not $pins[$key]) { throw "pawnio.txt names no $key." }
}
$carried = @(
    [ordered]@{
        type        = 'application'
        'bom-ref'   = "PawnIO_setup@$($pins.version)"
        name        = 'PawnIO_setup'
        version     = $pins.version
        hashes      = @([ordered]@{ alg = 'SHA-256'; content = $pins.sha256 })
        externalReferences = @([ordered]@{ type = 'distribution'; url = $pins.source })
    }
)
$folder = Join-Path $root 'crates\hwcockpit-hw\modules'
$files = Get-Sorted @(Get-ChildItem $folder -Filter '*.bin' | ForEach-Object { $_.Name })
foreach ($file in $files) {
    $name = [IO.Path]::GetFileNameWithoutExtension($file)
    $sum = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $folder $file)).Hash.ToLowerInvariant()
    $carried += [ordered]@{
        type        = 'library'
        'bom-ref'   = "PawnIO-module-$name"
        name        = $name
        licenses    = @([ordered]@{ expression = 'LGPL-2.1-or-later' })
        hashes      = @([ordered]@{ alg = 'SHA-256'; content = $sum })
    }
}
# The source of those modules, which the package and the diagnostic bundle
# carry beside them (ADR-0291): the one archive in that folder, by its name,
# the release in it, and the SHA-256 of the file as it lies there. Where it
# came from is the modules' repository at that release's tag. No licence is
# said for the whole: the archive holds the modules' source under their
# licence and the compiler under its own.
$archives = @(Get-ChildItem $folder -Filter 'PawnIO.Modules-*-source.zip' -File)
if ($archives.Count -ne 1) {
    throw "Beside the modules there is not exactly one source archive (PawnIO.Modules-*-source.zip), but $($archives.Count)."
}
$archive = $archives[0]
if ($archive.Name -notmatch '^PawnIO\.Modules-(.+)-source\.zip$') {
    throw "The name of the source archive names no release ($($archive.Name))."
}
$release = $Matches[1]
$carried += [ordered]@{
    type        = 'file'
    'bom-ref'   = "PawnIO-modules-source@$release"
    name        = $archive.Name
    version     = $release
    hashes      = @([ordered]@{
            alg     = 'SHA-256'
            content = (Get-FileHash -Algorithm SHA256 -LiteralPath $archive.FullName).Hash.ToLowerInvariant()
        })
    externalReferences = @([ordered]@{
            type = 'vcs'
            url  = "https://github.com/namazso/PawnIO.Modules/tree/$release"
        })
}
$components = @($components) + $carried
$carriedReferences = @($carried | ForEach-Object { $_.'bom-ref' })

$product = "HardwareCockpit@$Version"
$dependencies = @(
    [ordered]@{
        ref       = $product
        dependsOn = @(Get-Sorted (@($roots | ForEach-Object { Get-Reference $_ }) + $carriedReferences))
    }
) + @(foreach ($reference in (Get-Sorted $references.Keys)) {
        [ordered]@{
            ref       = $reference
            dependsOn = @(Get-Sorted @(Get-Ordinary $references[$reference] | ForEach-Object { Get-Reference $_ }))
        }
    })

$document = [ordered]@{
    bomFormat    = 'CycloneDX'
    specVersion  = '1.5'
    version      = 1
    metadata     = [ordered]@{
        tools     = [ordered]@{
            components = @([ordered]@{ type = 'application'; name = 'cargo'; version = $cargo })
        }
        component = [ordered]@{
            type      = 'application'
            'bom-ref' = $product
            name      = 'HardwareCockpit'
            version   = $Version
            licenses  = @([ordered]@{ expression = 'MPL-2.0' })
        }
    }
    components   = @($components)
    dependencies = $dependencies
}

$json = ($document | ConvertTo-Json -Depth 20) -replace "`r`n", "`n"
[IO.File]::WriteAllText($Path, "$json`n", [Text.UTF8Encoding]::new($false))
Write-Host "  Bill of materials: $(@($components).Count) components ($(Split-Path -Leaf $Path))"
