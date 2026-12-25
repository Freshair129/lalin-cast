<#
.SYNOPSIS
    Fails unless an updater .sig file was made with the key pair whose public key is in
    tauri.conf.json (plugins.updater.pubkey).

.DESCRIPTION
    The build signs with whatever private key the CI secret holds. A valid key from another pair
    builds and uploads normally, and every installed app then rejects the update. Both files are
    base64 of a minisign box whose second line is itself base64:

      public key: 2 bytes algorithm, 8 bytes key id, 32 bytes key
      signature:  2 bytes algorithm, 8 bytes key id, 64 bytes signature

    This compares the two key ids. It needs no secret. It does not verify the signature over the
    installer; it proves only that the right key pair was used.

.PARAMETER SignaturePath
    Path to the .sig file that `tauri build` wrote next to the installer.

.PARAMETER TauriConf
    Path to src-tauri/tauri.conf.json.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$SignaturePath,

    [Parameter(Mandatory = $true)]
    [string]$TauriConf
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Get-MinisignKeyId {
    param(
        [Parameter(Mandatory = $true)][AllowEmptyString()][string]$Encoded,
        [Parameter(Mandatory = $true)][int]$Length,
        [Parameter(Mandatory = $true)][string]$Source
    )
    try {
        $box = [System.Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($Encoded.Trim()))
        $lines = @($box -split "`r?`n")
        if ($lines.Count -lt 2 -or -not $lines[0].StartsWith('untrusted comment:')) {
            throw 'no minisign comment line'
        }
        $bytes = [Convert]::FromBase64String($lines[1].Trim())
    }
    catch {
        throw "$Source is not a base64 minisign box: $($_.Exception.Message)"
    }
    if ($bytes.Length -ne $Length) {
        throw "$Source holds $($bytes.Length) bytes, expected $Length."
    }
    # minisign prints a key id as a little-endian number, so reverse it to match its comments.
    $id = [byte[]]$bytes[2..9]
    [Array]::Reverse($id)
    return ([BitConverter]::ToString($id) -replace '-', '')
}

if (-not (Test-Path -LiteralPath $TauriConf -PathType Leaf)) {
    throw "TauriConf not found: '$TauriConf' -- pass the path to src-tauri/tauri.conf.json."
}
if (-not (Test-Path -LiteralPath $SignaturePath -PathType Leaf)) {
    throw "Signature file not found: '$SignaturePath' -- the build did not sign the installer."
}

try {
    $conf = Get-Content -LiteralPath $TauriConf -Raw | ConvertFrom-Json
    $pubkey = [string]$conf.plugins.updater.pubkey
}
catch {
    throw "Could not read plugins.updater.pubkey from '$TauriConf': $($_.Exception.Message)"
}

$expected = Get-MinisignKeyId -Encoded $pubkey -Length 42 -Source "plugins.updater.pubkey in '$TauriConf'"
$actual = Get-MinisignKeyId -Encoded ([string](Get-Content -LiteralPath $SignaturePath -Raw)) -Length 74 -Source "'$SignaturePath'"

if ($actual -cne $expected) {
    throw "Updater key id mismatch: the signature was made with key $actual, but the app trusts key $expected. Installed apps would reject this update. Delete the draft release, fix the signing secret, then retry. See docs/runbooks/SIGNING_KEY_CUSTODY.md."
}

Write-Host "OK: the updater signature key id $actual matches plugins.updater.pubkey"
