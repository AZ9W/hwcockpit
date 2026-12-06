# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Builds the application icon and the tray's state icons from their SVG sources.
#
#   .\scripts\build-icons.ps1
#
# Two drawings, not one. crates\hwcockpit-ui\icons\source\hwcockpit-instrument.svg
# is the master; scaled down to 16 px its dial turns thin. hwcockpit-instrument-16.svg
# is drawn on a 16 px grid and serves the sizes the tray and the title bar use.
# An .ico carries one image per size, so each size gets the drawing that works
# at that size. The emblem before this one, hwcockpit.svg and hwcockpit-16.svg,
# is kept beside them and built into nothing.
#
# The drawings are rasterised by resvg, which the window draws them with as
# well (crates\hwcockpit-ui\examples\rasterise.rs). The .ico is assembled
# here: it is a directory of PNG images, which Windows reads from Vista
# onwards.
#
# The tray's three state icons (ADR-0106) are the 16 px drawing with a
# badge in the lower right corner, composed here rather than kept as three
# more drawings, so that a change to the icon reaches all four:
#
#   warning        an amber triangle with an exclamation mark
#   emergency      a red disc with an exclamation mark
#   disconnected   a grey dial and a grey disc with a bar - nothing known
#
# Each badge sits on a disc of the icon's own background, so that it stays
# apart from the dial at 16 px. Shape and colour both differ: the colour is
# never all of it. The colours are the dark theme's `warn` and `bad`
# (`look.rs` in the window), because the badge stands on the icon's dark ground.
#
# Each state icon holds one image of 16 px. That is the size the tray is given
# of the normal icon as well: the tray asks for the program's icon at that
# size (`TRAY_PIXELS` and `normal_image` in crates\hwcockpit-ui\src\tray.rs,
# which say why it is not the window's icon), and `Image::from_bytes` takes
# the largest image of an .ico - so a state icon with more sizes would be
# drawn at another size than the icon it replaces.
#
# Results, all checked in:
#   crates\hwcockpit-ui\icons\icon.ico               the window, the tray and the installer
#   crates\hwcockpit-ui\icons\icon.png               512 px, for anything that wants a picture
#   crates\hwcockpit-ui\icons\tray-warning.ico       the tray while something is amiss
#   crates\hwcockpit-ui\icons\tray-emergency.ico     the tray while the emergency rule holds
#   crates\hwcockpit-ui\icons\tray-disconnected.ico  the tray without a connection

[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$icons = Join-Path $root 'crates\hwcockpit-ui\icons'
$source = Join-Path $icons 'source'
$work = Join-Path ([IO.Path]::GetTempPath()) "hwcockpit-icons-$PID"

# Which drawing serves which size. 16 to 24 px take the grid drawing; from 32
# px on, the master is legible.
$small = 16, 20, 24
$large = 32, 40, 48, 64, 256, 512

# Writes `<size>x<size>.png` of the drawing into the folder, for each size.
function Rasterise([string]$svg, [int[]]$sizes, [string]$into) {
    cargo run --quiet -p hwcockpit-ui --example rasterise -- $svg $into @sizes
    if ($LASTEXITCODE -ne 0) { throw "Rasterising failed: $svg" }
}

# ICONDIR, then one ICONDIRENTRY of 16 bytes per image, then the PNGs.
# A width or height of 0 means 256.
function Write-Ico([object[]]$images, [string]$ico) {
    $stream = [IO.File]::Create($ico)
    $out = New-Object IO.BinaryWriter $stream
    try {
        $out.Write([uint16]0)
        $out.Write([uint16]1)
        $out.Write([uint16]$images.Count)
        $offset = 6 + 16 * $images.Count
        # In @() so that one image stays a list of one: a single result of a
        # loop is unwrapped, and $data[0] would be its first byte.
        $data = @(foreach ($image in $images) { , [IO.File]::ReadAllBytes($image.Path) })
        for ($i = 0; $i -lt $images.Count; $i++) {
            $side = [byte]($images[$i].Size % 256)
            $out.Write($side)
            $out.Write($side)
            $out.Write([byte]0)
            $out.Write([byte]0)
            $out.Write([uint16]1)
            $out.Write([uint16]32)
            $out.Write([uint32]$data[$i].Length)
            $out.Write([uint32]$offset)
            $offset += $data[$i].Length
        }
        foreach ($bytes in $data) { $out.Write($bytes) }
    } finally {
        $out.Dispose()
    }
}

# The badges, on the 16 px grid of hwcockpit-instrument-16.svg. The disc of the icon's
# background is 9 px across and ends at the corner; the badge inside it is 7 px,
# and its marks are whole pixels on column 11.
$cut = '<circle cx="11.5" cy="11.5" r="4.5" fill="#14181e"/>'
$badges = [ordered]@{
    'warning'      = $cut +
        '<path d="M11.5 7.5 L15.5 14.5 H7.5 Z" fill="#d9a441" stroke="#d9a441" stroke-width="0.6" stroke-linejoin="round"/>' +
        '<rect x="11" y="10" width="1" height="2" fill="#14181e"/>' +
        '<rect x="11" y="13" width="1" height="1" fill="#14181e"/>'
    'emergency'    = $cut +
        '<circle cx="11.5" cy="11.5" r="3.5" fill="#e2686b"/>' +
        '<rect x="11" y="9" width="1" height="3" fill="#ffffff"/>' +
        '<rect x="11" y="13" width="1" height="1" fill="#ffffff"/>'
    'disconnected' = $cut +
        '<circle cx="11.5" cy="11.5" r="3.5" fill="#8b949e"/>' +
        '<rect x="9" y="11" width="5" height="1" fill="#14181e"/>'
}

New-Item -ItemType Directory -Force $work | Out-Null
try {
    Write-Host 'Rasterising the templates ...'
    Rasterise (Join-Path $source 'hwcockpit-instrument-16.svg') $small (Join-Path $work 'small')
    Rasterise (Join-Path $source 'hwcockpit-instrument.svg') $large (Join-Path $work 'large')

    $images = @(
        foreach ($size in $small) { @{ Size = $size; Path = Join-Path $work "small\${size}x${size}.png" } }
        foreach ($size in $large | Where-Object { $_ -le 256 }) {
            @{ Size = $size; Path = Join-Path $work "large\${size}x${size}.png" }
        }
    )
    $ico = Join-Path $icons 'icon.ico'
    Write-Ico $images $ico
    Copy-Item (Join-Path $work 'large\512x512.png') (Join-Path $icons 'icon.png') -Force

    Write-Host 'Rasterising the states of the notification area ...'
    $drawing = [IO.File]::ReadAllText((Join-Path $source 'hwcockpit-instrument-16.svg'))
    foreach ($state in $badges.Keys) {
        $svg = $drawing
        if ($state -eq 'disconnected') {
            # A grey dial and a dimmer pointer: nothing is known, so nothing is
            # shown in the colour that stands for the program at work.
            $svg = $svg.Replace('#56b6c2', '#6b7480').Replace('#e8ecf1', '#9aa3ad')
        }
        $svg = $svg.Replace('</svg>', "  $($badges[$state])`n</svg>")
        $composed = Join-Path $work "tray-$state.svg"
        [IO.File]::WriteAllText($composed, $svg)
        $into = Join-Path $work "tray-$state"
        Rasterise $composed @(16) $into
        Write-Ico @(@{ Size = 16; Path = Join-Path $into '16x16.png' }) (Join-Path $icons "tray-$state.ico")
    }

    Write-Host "Done: $ico ($($images.Count) sizes), icon.png and $($badges.Count) states"
} finally {
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
