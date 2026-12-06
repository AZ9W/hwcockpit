# SPDX-License-Identifier: MPL-2.0
#
# This Source Code Form is subject to the terms of the Mozilla Public
# License, v. 2.0. If a copy of the MPL was not distributed with this
# file, You can obtain one at https://mozilla.org/MPL/2.0/.

# Signing and checking a signature, for the scripts that build what goes to
# others: the setup package (build-installer.ps1, ADR-0227) and the
# diagnostic bundle (build-diagnostic.ps1, ADR-0274). Dot-sourced by them:
#
#   . (Join-Path $PSScriptRoot 'signing.ps1')
#
# The script that dot-sources it names the certificate in `$Thumbprint`, its
# SHA-1 thumbprint or nothing; `Set-Signature` then signs or does nothing.

# Where a timestamp comes from. A signature without one stops being valid the
# day the certificate expires; with one it keeps saying who built this and
# when, for as long as the timestamp authority is trusted.
$signTimestamp = 'http://timestamp.digicert.com'

# `signtool.exe` ships with the Windows SDK and is not on the path by default.
# Looked up only when there is something to sign, so a machine without the SDK
# can still build unsigned programs.
function Find-SignTool {
    $known = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($known) { return $known.Source }
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $found = Get-ChildItem -Path $kits -Filter signtool.exe -Recurse -ErrorAction SilentlyContinue |
        Where-Object { $_.FullName -like '*\x64\*' } |
        Sort-Object FullName -Descending | Select-Object -First 1
    if (-not $found) {
        throw 'Signing was asked for, but signtool.exe cannot be found. It belongs to the Windows SDK.'
    }
    return $found.FullName
}

# Signs one file, or does nothing at all when no certificate was named.
function Set-Signature {
    param([Parameter(Mandatory)][string]$Path)

    if (-not $Thumbprint) { return }
    if (-not $script:signTool) { $script:signTool = Find-SignTool }

    & $script:signTool sign /fd SHA256 /sha1 $Thumbprint `
        /tr $signTimestamp /td SHA256 /q $Path
    if ($LASTEXITCODE -ne 0) {
        throw "signtool failed for $(Split-Path -Leaf $Path) ($LASTEXITCODE)."
    }
    Write-Host "  signed: $(Split-Path -Leaf $Path)"
}

# Checks one signature the way a person's machine will (ADR-0227):
# signtool's default Authenticode policy (/pa), then that the signer is the
# certificate named - a valid signature by anybody else is not this
# release's - and that it carries a timestamp, without which it would end
# with the certificate.
function Assert-Signature {
    param([Parameter(Mandatory)][string]$Path)

    if (-not $script:signTool) { $script:signTool = Find-SignTool }
    $leaf = Split-Path -Leaf $Path
    & $script:signTool verify /pa /q $Path
    if ($LASTEXITCODE -ne 0) {
        throw "signtool verify /pa rejects the signature of $leaf ($LASTEXITCODE)."
    }
    $signature = Get-AuthenticodeSignature -LiteralPath $Path
    if ($signature.Status -ne 'Valid') {
        throw "The signature of $leaf is not valid: $($signature.StatusMessage)"
    }
    if ($signature.SignerCertificate.Thumbprint -ne ($Thumbprint -replace '\s', '')) {
        throw "$leaf is signed with $($signature.SignerCertificate.Thumbprint), not with $Thumbprint."
    }
    if (-not $signature.TimeStamperCertificate) {
        throw "The signature of $leaf carries no timestamp."
    }
    Write-Host "  checked: $leaf"
}
