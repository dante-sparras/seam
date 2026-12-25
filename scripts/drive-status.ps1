#requires -Version 7.0
[CmdletBinding()]
param(
    [switch] $InstalledService
)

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

$copies = @('one', 'two') | ForEach-Object { "drive-$PID-$_" }
$started = [Collections.Generic.List[Diagnostics.Process]]::new()
$installed = [Collections.Generic.List[string]]::new()

function Get-Status([string] $Instance) {
    $output = & $seam status --json --instance $Instance
    if ($LASTEXITCODE -ne 0) { throw "seam status for $Instance ended with exit code $LASTEXITCODE." }
    $output | ConvertFrom-Json
}

function Assert-Equal($Expected, $Actual, [string] $What) {
    if ($Expected -ne $Actual) { throw "$What is '$Actual', not '$Expected'." }
    Write-Output "ok  $What is '$Actual'"
}

function Start-Program([string] $Path, [string[]] $Arguments) {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -PassThru -WindowStyle Hidden
    $started.Add($process)
    $process
}

function Wait-Running([string] $Instance, [string] $Program) {
    $deadline = [DateTime]::UtcNow.AddSeconds(10)
    while ([DateTime]::UtcNow -lt $deadline) {
        if ((Get-Status $Instance).$Program.running) { return }
        Start-Sleep -Milliseconds 50
    }
    throw "The $Program of $Instance did not start: $(& $seam status --instance $Instance)"
}

try {
    $before = Get-Status $copies[0]
    Assert-Equal $false $before.app.running 'app running before it starts'
    Assert-Equal $false $before.service.running 'service running before it starts'

    $apps = @{}
    foreach ($copy in $copies) {
        $apps[$copy] = Start-Program $app @('--instance', $copy)
        if ($InstalledService) {
            $installed.Add($copy)
            & $service install --instance $copy
            if ($LASTEXITCODE -ne 0) { throw "Installing the service of $copy ended with exit code $LASTEXITCODE." }
        }
        else {
            $null = Start-Program $service @('console', '--instance', $copy)
        }
    }

    $servicePids = [Collections.Generic.HashSet[int]]::new()
    foreach ($copy in $copies) {
        Wait-Running $copy 'app'
        Wait-Running $copy 'service'
        $status = Get-Status $copy
        Assert-Equal $copy $status.instance 'instance'
        Assert-Equal $apps[$copy].Id $status.app.pid "app process of $copy"
        Assert-Equal $false $status.app.as_system "app of $copy running as SYSTEM"
        Assert-Equal ([bool] $InstalledService) $status.service.as_system "service of $copy running as SYSTEM"
        $null = $servicePids.Add($status.service.pid)
    }
    Assert-Equal 2 $servicePids.Count 'number of separate services'

    Stop-Process -InputObject $apps[$copies[0]]
    $apps[$copies[0]].WaitForExit()
    Assert-Equal $false (Get-Status $copies[0]).app.running 'app of the first copy running after it stops'
    Assert-Equal $true (Get-Status $copies[0]).service.running 'service of the first copy still running'
    Assert-Equal $true (Get-Status $copies[1]).app.running 'app of the second copy still running'

    if ($InstalledService) {
        foreach ($copy in $copies) {
            & $service uninstall --instance $copy
            if ($LASTEXITCODE -ne 0) { throw "Uninstalling the service of $copy ended with exit code $LASTEXITCODE." }
            $null = $installed.Remove($copy)
            Assert-Equal $false (Get-Status $copy).service.running "service of $copy running after uninstall"
            Assert-Equal $false (Test-Path (Join-Path $env:ProgramFiles "Seam/$copy")) "folder of $copy left behind"
        }
    }
}
finally {
    foreach ($process in $started) {
        if (-not $process.HasExited) { Stop-Process -InputObject $process }
    }
    foreach ($copy in @($installed)) { & $service uninstall --instance $copy }
}
