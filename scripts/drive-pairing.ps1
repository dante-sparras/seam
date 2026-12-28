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
$twin = "drive-$PID-twin"
$copies = @($desktop, $laptop, $stranger, $twin)
$ports = @{}

function Start-App([string] $Copy, [string] $Name = $Copy) {
    $address = $OnTheNetwork ? "[::]:$($ports[$Copy])" : "127.0.0.1:$($ports[$Copy])"
    $process = Start-Program $app @('--instance', $Copy, '--name', $Name, '--listen', $address)
    $null = Wait-Until "app of $Copy running" { (& $seam status --json --instance $Copy | ConvertFrom-Json).app.state -eq 'running' }
    $process
}

try {
    foreach ($copy in $copies) { $ports[$copy] = Get-FreePort }
    $desktopApp = Start-App $desktop
    $laptopApp = Start-App $laptop
    Assert-Equal 'No computers are paired. To pair one, run: seam pair' (& $seam computers --instance $desktop | Select-Object -Last 1) 'list before pairing'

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
    Assert-Equal "${laptop}: connected, may do nothing to this computer, person unknown" (& $seam computers --instance $desktop | Select-Object -Last 1) 'list after pairing'

    Stop-Process -InputObject $laptopApp
    $laptopApp.WaitForExit()
    Wait-Until 'desktop noticing that the laptop is gone' { (Get-Connections $desktop) -eq "$laptop=False" } -Seconds 15
    if ($OnTheNetwork) { $ports[$laptop] = Get-FreePort }
    $laptopApp = Start-App $laptop
    Wait-Until 'desktop connected again after a restart' { (Get-Connections $desktop) -eq "$laptop=True" }
    Wait-Until 'laptop connected again after a restart' { (Get-Connections $laptop) -eq "$desktop=True" }

    foreach ($crashing in @(@($desktop, $laptop, $desktopApp), @($laptop, $desktop, $laptopApp))) {
        $copy, $other, $process = $crashing
        Stop-Process -InputObject $process
        $process.WaitForExit()
        $null = Start-App $copy
        Wait-Until "$copy connected again soon after a crash" { (Get-Connections $copy) -eq "$other=True" } -Seconds 6
    }

    $strangerApp = Start-App $stranger
    $desktopAsTyped = $OnTheNetwork ? $desktop : "127.0.0.1:$($ports[$desktop])"
    $refused = Start-Pair $stranger @($desktopAsTyped)
    Assert-Equal 1 (Wait-Exit $refused) 'exit code when the desktop is not waiting'
    Assert-Equal 'Not paired: the other computer is not waiting to pair, or stopped' $refused.StandardError.ReadToEnd().Trim() 'reason when the desktop is not waiting'

    $waiting = Start-Pair $desktop @()
    $null = Read-Until $waiting 'run: seam pair'
    $waiting.StandardInput.WriteLine('yes')
    $calling = Start-Pair $stranger @($desktopAsTyped)
    $question = Read-Until $waiting '[y/N]'
    Assert-Equal $true ($question -match "\n    \d{3} \d{3}\r?\n\r?\nDoes $stranger show the same code\? \[y/N\]") 'question being shown'
    $calling.StandardInput.WriteLine('yes')
    Assert-Equal '' (Get-Connections $stranger) 'computers paired by a yes typed before the code'
    $waiting.StandardInput.WriteLine('no')
    Assert-Equal 1 (Wait-Exit $waiting) 'exit code after saying no'
    Assert-Equal 1 (Wait-Exit $calling) 'exit code when the other side said no'
    Assert-Equal 'Not paired: you said the codes differ' $waiting.StandardError.ReadToEnd().Trim() 'reason after saying no'
    Assert-Equal 'Not paired: the other computer said the codes differ' $calling.StandardError.ReadToEnd().Trim() 'reason when the other side said no'
    Assert-Equal "$laptop=True" (Get-Connections $desktop) 'computers paired with the desktop'
    Assert-Equal '' (Get-Connections $stranger) 'computers paired with the stranger'

    $desktopId = (& $seam computers --json --instance $laptop | ConvertFrom-Json).paired[0].id
    Stop-Process -InputObject $strangerApp
    $strangerApp.WaitForExit()
    $claim = ConvertTo-Json -AsArray @{ id = $desktopId; name = $desktop; addresses = @("127.0.0.1:$($ports[$desktop])") }
    Set-Content -LiteralPath (Join-Path $env:LOCALAPPDATA "Seam/$stranger/paired.json") -Value $claim
    $null = Start-App $stranger
    Start-Sleep -Seconds 5
    Assert-Equal "$desktop=False" (Get-Connections $stranger) 'stranger that claims to be paired'
    Assert-Equal "$laptop=True" (Get-Connections $desktop) 'computers the desktop accepts'

    $null = Start-App $twin $laptop
    $waiting = Start-Pair $twin @('--json')
    $null = Read-Step $waiting 'waiting'
    $calling = Start-Pair $desktop @("127.0.0.1:$($ports[$twin])", '--json')
    foreach ($side in $calling, $waiting) {
        $null = Read-Step $side 'compare'
        $side.StandardInput.WriteLine('yes')
    }
    foreach ($side in $calling, $waiting) { Assert-Equal 0 (Wait-Exit $side) 'exit code of pairing with a second computer of the same name' }
    Wait-Until 'two computers with one name connected' { (Get-Connections $desktop) -eq "$laptop=True,$laptop=True" }
    $twinId = (& $seam status --json --instance $twin | ConvertFrom-Json).this_computer.id
    $refused = (& $seam unpair $laptop --instance $desktop 2>&1) -join ' '
    Assert-Equal 1 $LASTEXITCODE 'exit code of unpairing by a name that two computers have'
    Assert-Equal $true ($refused -match 'more than one paired computer is named') 'reason naming the problem'

    Assert-Equal "$laptop is not paired with this computer any more" (& $seam unpair $twinId.ToUpperInvariant() --instance $desktop) 'answer to unpairing by id'
    $left = (& $seam computers --json --instance $desktop | ConvertFrom-Json).paired
    Assert-Equal "1 $true $false" "$(@($left).Count) $($left[0].connected) $($left[0].id -eq $twinId)" 'other computer with that name staying connected'
    Wait-Until 'unpaired computer showing the desktop as not connected' { (Get-Connections $twin) -eq "$desktop=False" } -Seconds 3
    Start-Sleep -Seconds 4
    Assert-Equal "$desktop=False" (Get-Connections $twin) 'unpaired computer after it tried again'
    $refused = (& $seam unpair $twinId --instance $desktop 2>&1) -join ' '
    Assert-Equal $true ($refused -match 'no paired computer has the id') 'unpairing a second time being refused'

    $gone = & $seam unpair $laptop --json --instance $desktop | ConvertFrom-Json
    Assert-Equal $laptop $gone.name 'name in the JSON answer'
    Assert-Equal '' (Get-Connections $desktop) 'computers paired after unpairing both'
}
finally {
    Stop-Started
    Remove-AppData $copies
}
exit 0
