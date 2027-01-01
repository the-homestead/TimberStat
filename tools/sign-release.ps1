<#
Signs a draft release with the update key. See "Signing a release" in RELEASE.md.
Needs gh (signed in) and minisign. It uploads the signature but does not publish the draft.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidatePattern('^\d+\.\d+\.\d+$')][string]$Version,
    [Parameter(Mandatory)][string]$Key
)
$ErrorActionPreference = 'Stop'
# Programs are called with .exe: a profile or module can make plain `gh` mean something else.
$repo = 'the-homestead/TimberStat'
$tag = "v$Version"
$root = Split-Path $PSScriptRoot
$publicKey = Join-Path $root 'crates/app/update-key.pub'

function Assert-Success([string]$What) {
    if ($LASTEXITCODE -ne 0) { throw "$What failed" }
}

$commit = git -C $root rev-parse "$tag^{commit}"
Assert-Success "Finding the local tag $tag"

$dir = Join-Path ([IO.Path]::GetTempPath()) "timberstat-sign-$([guid]::NewGuid())"
$null = New-Item -ItemType Directory $dir
try {
    gh.exe release download $tag --repo $repo --dir $dir
    Assert-Success 'Downloading the release'

    $sums = Join-Path $dir 'SHA256SUMS.txt'
    $listed = @{}
    foreach ($line in Get-Content $sums) {
        if ($line -notmatch '^([0-9a-f]{64}) [ *](.+)$') { throw "Unexpected line in SHA256SUMS.txt: $line" }
        $listed[$Matches[2]] = $Matches[1]
    }
    # The updater of each architecture needs its own installer.
    foreach ($arch in 'x64', 'arm64') {
        $setup = "TimberStat-$Version-windows-$arch-setup.exe"
        if (-not $listed.ContainsKey($setup)) { throw "SHA256SUMS.txt does not list $setup" }
    }

    foreach ($name in $listed.Keys) {
        $file = Join-Path $dir $name
        # .NET directly: Get-FileHash is not always loaded in Windows PowerShell 5.1 (seen on a real machine).
        $sha = [Security.Cryptography.SHA256]::Create()
        $stream = [IO.File]::OpenRead($file)
        try { $hash = [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-', '').ToLowerInvariant() }
        finally { $stream.Dispose(); $sha.Dispose() }
        if ($hash -ne $listed[$name]) { throw "$name does not match SHA256SUMS.txt" }
        if ($name -like 'TimberStat-*') {
            # Built by the release workflow from the very commit this computer has tagged.
            gh.exe attestation verify $file --repo $repo --source-digest $commit `
                --signer-workflow "$repo/.github/workflows/release.yml"
            Assert-Success "Verifying where $name was built"
        }
    }

    minisign.exe -S -s $Key -m $sums -x "$sums.minisig" -t "TimberStat $Version"
    Assert-Success 'Signing'
    # Catches signing with a key other than the one the app has.
    minisign.exe -V -p $publicKey -m $sums -x "$sums.minisig"
    Assert-Success 'Checking the signature against crates/app/update-key.pub'

    gh.exe release upload $tag "$sums.minisig" --repo $repo --clobber
    Assert-Success 'Uploading the signature'
}
finally {
    Remove-Item -LiteralPath $dir -Recurse -Force
}
Write-Host "Signed. Publish it with: gh release edit $tag --repo $repo --draft=false --latest"
