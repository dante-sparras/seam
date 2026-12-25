#requires -Version 7.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string] $To
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot
$pinned = Get-Content -LiteralPath (Join-Path $root 'cua-driver.json') -Raw | ConvertFrom-Json
$marker = Join-Path $To 'sha256.txt'
if ((Test-Path -LiteralPath $marker) -and (Get-Content -LiteralPath $marker -Raw).Trim() -eq $pinned.sha256) { exit 0 }

$downloads = Join-Path $root 'target/downloads'
$null = New-Item -ItemType Directory -Path $downloads -Force
$archive = Join-Path $downloads "$($pinned.sha256).zip"
if (-not (Test-Path -LiteralPath $archive)) {
    $unchecked = "$archive.$PID"
    Invoke-WebRequest -Uri $pinned.url -OutFile $unchecked -MaximumRetryCount 3 -RetryIntervalSec 2
    $hash = (Get-FileHash -LiteralPath $unchecked -Algorithm SHA256).Hash
    if ($hash -ne $pinned.sha256) {
        Remove-Item -LiteralPath $unchecked
        throw "The download of cua-driver $($pinned.version) has the hash $hash, not $($pinned.sha256). Check the release before you change cua-driver.json."
    }
    Move-Item -LiteralPath $unchecked -Destination $archive -Force
}

$unpacked = Join-Path $downloads "unpacked-$PID"
Expand-Archive -LiteralPath $archive -DestinationPath $unpacked -Force
$null = New-Item -ItemType Directory -Path $To -Force
Get-ChildItem -LiteralPath $unpacked -File -Recurse | Copy-Item -Destination $To -Force
Remove-Item -LiteralPath $unpacked -Recurse
Set-Content -LiteralPath $marker -Value $pinned.sha256
Write-Output "cua-driver $($pinned.version) is in $To"
exit 0
