#requires -Version 7.0
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot
cargo build --quiet --workspace --manifest-path (Join-Path $root 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
$metadata = cargo metadata --no-deps --format-version 1 --manifest-path (Join-Path $root 'Cargo.toml') | ConvertFrom-Json
$programs = Join-Path $metadata.target_directory 'debug'
$seam = Join-Path $programs 'seam.exe'
$app = Join-Path $programs 'seam-app.exe'
$service = Join-Path $programs 'seam-service.exe'

$started = [Collections.Generic.List[Diagnostics.Process]]::new()

function Assert-Equal($Expected, $Actual, [string] $What) {
    if ($Expected -ne $Actual) { throw "$What is '$Actual', not '$Expected'." }
    Write-Output "ok  $What is '$Actual'"
}

function Start-Program([string] $Path, [string[]] $Arguments) {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -PassThru -WindowStyle Hidden
    $started.Add($process)
    $process
}

function Wait-Until([string] $What, [scriptblock] $Condition, [int] $Seconds = 10) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) {
            Write-Output "ok  $What"
            return
        }
        Start-Sleep -Milliseconds 50
    }
    throw "Within $Seconds seconds this did not happen: $What."
}

function Stop-Started {
    foreach ($process in $started) {
        if (-not $process.HasExited) {
            Stop-Process -InputObject $process
            $process.WaitForExit()
        }
    }
}

function Remove-AppData([string[]] $Instances) {
    foreach ($instance in $Instances) {
        $folder = Join-Path $env:LOCALAPPDATA "Seam/$instance"
        if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
    }
}
