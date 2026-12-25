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

function Get-FreePort {
    $socket = [Net.Sockets.UdpClient]::new([Net.IPEndPoint]::new([Net.IPAddress]::Loopback, 0))
    try { $socket.Client.LocalEndPoint.Port } finally { $socket.Dispose() }
}

function Get-Connections([string] $Copy) {
    $computers = @(& $seam computers --json --instance $Copy | ConvertFrom-Json)
    ($computers | ForEach-Object { "$($_.name)=$($_.connected)" }) -join ','
}

function Start-Pair([string] $Copy, [string[]] $Arguments) {
    $start = [Diagnostics.ProcessStartInfo]::new($seam)
    foreach ($argument in @('pair', '--instance', $Copy) + $Arguments) { $start.ArgumentList.Add($argument) }
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [Diagnostics.Process]::Start($start)
    $started.Add($process)
    $process
}

function Read-Step([Diagnostics.Process] $Process, [string] $State) {
    while ($true) {
        $line = $Process.StandardOutput.ReadLineAsync()
        if (-not $line.Wait(15000)) { throw "seam pair did not reach '$State' in time." }
        if ($null -eq $line.Result) { throw "seam pair ended before '$State': $($Process.StandardError.ReadToEnd())" }
        $step = $line.Result | ConvertFrom-Json
        if ($step.state -eq $State) { return $step }
        if ($step.state -eq 'failed') { throw "seam pair failed before '$State': $($step.reason)" }
    }
}

function Read-Until([Diagnostics.Process] $Process, [string] $Text) {
    $seen = ''
    $character = [char[]]::new(1)
    while (-not $seen.EndsWith($Text)) {
        $read = $Process.StandardOutput.ReadAsync($character, 0, 1)
        if (-not $read.Wait(15000) -or $read.Result -eq 0) { throw "seam pair did not show '$Text', only '$seen'." }
        $seen += $character[0]
    }
    $seen
}

function Wait-Exit([Diagnostics.Process] $Process) {
    if (-not $Process.WaitForExit(15000)) { throw 'seam pair did not end.' }
    $Process.ExitCode
}

function Connect-Copies([string] $Caller, [string] $Waiter, [string] $WaiterAddress) {
    $waiting = Start-Pair $Waiter @('--json')
    $null = Read-Step $waiting 'waiting'
    $calling = Start-Pair $Caller @($WaiterAddress, '--json')
    foreach ($side in @($calling, $waiting)) {
        $null = Read-Step $side 'compare'
        $side.StandardInput.WriteLine('yes')
    }
    foreach ($side in @($calling, $waiting)) {
        if ((Wait-Exit $side) -ne 0) { throw "$Caller and $Waiter did not pair." }
    }
    Wait-Until "$Caller and $Waiter paired and connected" {
        (Get-Connections $Caller) -eq "$Waiter=True" -and (Get-Connections $Waiter) -eq "$Caller=True"
    }
}
