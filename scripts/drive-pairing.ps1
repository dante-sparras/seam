#requires -Version 7.0
[CmdletBinding()]
param(
    [switch] $OnTheNetwork
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

. (Join-Path $PSScriptRoot 'driving.ps1')

$desktop = "drive-$PID-desktop"
$laptop = "drive-$PID-laptop"
$stranger = "drive-$PID-stranger"
$copies = @($desktop, $laptop, $stranger)
$ports = @{}

function Get-FreePort {
    $socket = [Net.Sockets.UdpClient]::new([Net.IPEndPoint]::new([Net.IPAddress]::Loopback, 0))
    try { $socket.Client.LocalEndPoint.Port } finally { $socket.Dispose() }
}

function Start-App([string] $Copy) {
    $address = $OnTheNetwork ? "[::]:$($ports[$Copy])" : "127.0.0.1:$($ports[$Copy])"
    $process = Start-Program $app @('--instance', $Copy, '--name', $Copy, '--listen', $address)
    $null = Wait-Until "app of $Copy running" { (& $seam status --json --instance $Copy | ConvertFrom-Json).app.state -eq 'running' }
    $process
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

function Wait-Exit([Diagnostics.Process] $Process) {
    if (-not $Process.WaitForExit(15000)) { throw 'seam pair did not end.' }
    $Process.ExitCode
}

try {
    foreach ($copy in $copies) { $ports[$copy] = Get-FreePort }
    $null = Start-App $desktop
    $laptopApp = Start-App $laptop
    Assert-Equal 'No computers are paired. To pair one, run: seam pair' (& $seam computers --instance $desktop) 'list before pairing'

    $waiting = Start-Pair $laptop @('--json')
    Assert-Equal $laptop (Read-Step $waiting 'waiting').as_name 'name to pair with'
    $laptopAsTyped = $OnTheNetwork ? $laptop.ToUpperInvariant() : "127.0.0.1:$($ports[$laptop])"
    $calling = Start-Pair $desktop @($laptopAsTyped, '--json')
    $shownOnDesktop = Read-Step $calling 'compare'
    $shownOnLaptop = Read-Step $waiting 'compare'
    Assert-Equal $shownOnDesktop.code $shownOnLaptop.code 'code on the laptop'
    Assert-Equal $true ($shownOnDesktop.code -match '^\d{3} \d{3}$') 'code being six digits'
    Assert-Equal $laptop $shownOnDesktop.computer 'computer shown on the desktop'
    $calling.StandardInput.WriteLine('yes')
    Assert-Equal '' (Get-Connections $desktop) 'computers paired after one yes'
    $waiting.StandardInput.WriteLine('yes')
    Assert-Equal 0 (Wait-Exit $calling) 'exit code on the desktop'
    Assert-Equal 0 (Wait-Exit $waiting) 'exit code on the laptop'
    Wait-Until 'desktop connected to the laptop' { (Get-Connections $desktop) -eq "$laptop=True" }
    Wait-Until 'laptop connected to the desktop' { (Get-Connections $laptop) -eq "$desktop=True" }
    Assert-Equal "${laptop}: connected" (& $seam computers --instance $desktop) 'list after pairing'

    Stop-Process -InputObject $laptopApp
    $laptopApp.WaitForExit()
    Wait-Until 'desktop noticing that the laptop is gone' { (Get-Connections $desktop) -eq "$laptop=False" } -Seconds 15
    if ($OnTheNetwork) { $ports[$laptop] = Get-FreePort }
    $null = Start-App $laptop
    Wait-Until 'desktop connected again after a restart' { (Get-Connections $desktop) -eq "$laptop=True" }
    Wait-Until 'laptop connected again after a restart' { (Get-Connections $laptop) -eq "$desktop=True" }

    $strangerApp = Start-App $stranger
    $desktopAsTyped = $OnTheNetwork ? $desktop : "127.0.0.1:$($ports[$desktop])"
    $refused = Start-Pair $stranger @($desktopAsTyped)
    Assert-Equal 1 (Wait-Exit $refused) 'exit code when the desktop is not waiting'
    Assert-Equal 'Not paired: the other computer is not waiting to pair, or stopped' $refused.StandardError.ReadToEnd().Trim() 'reason when the desktop is not waiting'

    $waiting = Start-Pair $desktop @()
    $null = Wait-Until 'desktop waiting to pair' { $waiting.StandardOutput.Peek() -ge 0 }
    $calling = Start-Pair $stranger @($desktopAsTyped)
    $waiting.StandardInput.WriteLine('no')
    Assert-Equal 1 (Wait-Exit $waiting) 'exit code after saying no'
    Assert-Equal 1 (Wait-Exit $calling) 'exit code when the other side said no'
    Assert-Equal $true ($waiting.StandardOutput.ReadToEnd() -match "\n    \d{3} \d{3}\r?\n\r?\nDoes $stranger show the same code\? \[y/N\]") 'question being shown'
    Assert-Equal 'Not paired: you said the codes differ' $waiting.StandardError.ReadToEnd().Trim() 'reason after saying no'
    Assert-Equal 'Not paired: the other computer said the codes differ' $calling.StandardError.ReadToEnd().Trim() 'reason when the other side said no'
    Assert-Equal "$laptop=True" (Get-Connections $desktop) 'computers paired with the desktop'
    Assert-Equal '' (Get-Connections $stranger) 'computers paired with the stranger'

    $desktopId = (& $seam computers --json --instance $laptop | ConvertFrom-Json)[0].id
    Stop-Process -InputObject $strangerApp
    $strangerApp.WaitForExit()
    $claim = ConvertTo-Json -AsArray @{ id = $desktopId; name = $desktop; address = "127.0.0.1:$($ports[$desktop])" }
    Set-Content -LiteralPath (Join-Path $env:LOCALAPPDATA "Seam/$stranger/paired.json") -Value $claim
    $null = Start-App $stranger
    Start-Sleep -Seconds 5
    Assert-Equal "$desktop=False" (Get-Connections $stranger) 'stranger that claims to be paired'
    Assert-Equal "$laptop=True" (Get-Connections $desktop) 'computers the desktop accepts'
}
finally {
    Stop-Started
    Remove-AppData $copies
}
exit 0
