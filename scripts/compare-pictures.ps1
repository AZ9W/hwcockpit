# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Draws every picture of the window and sets each beside an earlier one
# (ADR-0218, "The kept pictures").
#
#   .\scripts\compare-pictures.ps1
#   .\scripts\compare-pictures.ps1 -Keep     # the pictures drawn now become the earlier ones
#
# Draws every shot of `crates/hwcockpit-ui/src/pictures.rs` from the made-up
# service, without a window, into target\pictures\egui\. Where
# target\pictures\reference\ holds a picture of the same name, it prints the
# share of pixels apart, as a whole and per region of the frame, and leaves a
# picture of where in target\pictures\difference\. A shot of the overview's
# hour (`charts: true`) is drawn into target\pictures\egui\ as the hour alone,
# cut out where it was drawn, whether an earlier picture is there or not, and
# compared per region of the hour, its charts' heads and each chart
# (`compared_part` and `hour_regions` in pictures.rs). A box of a shot that
# lies outside its picture is said as such.
#
# The earlier pictures are whatever was put there: with -Keep, the ones this
# run drew, so that a change is drawn first, then made, then drawn again and
# compared - over every shot, where the kept pictures of `kept.rs`, which
# `test.ps1` holds the window to, are a few dozen of them.
#
# Not part of test.ps1: it draws all of the shots, which takes minutes.

param(
    # Copies the pictures drawn by this run to target\pictures\reference\.
    [switch]$Keep
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$pictures = Join-Path $root 'target\pictures'

& cargo test -p hwcockpit-ui --features mock --manifest-path (Join-Path $root 'Cargo.toml') every_picture_beside_an_earlier_one -- --ignored --nocapture
if ($LASTEXITCODE -ne 0) { throw 'The window''s pictures could not be drawn.' }

if ($Keep) {
    $reference = Join-Path $pictures 'reference'
    New-Item -ItemType Directory -Force $reference | Out-Null
    Copy-Item -Path (Join-Path $pictures 'egui\*.png') -Destination $reference -Force
    Write-Host "Kept as the earlier pictures: $reference"
}

Write-Host ''
Write-Host "Pictures: $pictures"
