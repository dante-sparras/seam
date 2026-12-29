#requires -Version 7.0
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

. (Join-Path $PSScriptRoot 'driving.ps1')
. (Join-Path $PSScriptRoot 'display.ps1')
. (Join-Path $PSScriptRoot 'report.ps1')

$desktop = "drive-$PID-desktop"
$laptop = "drive-$PID-laptop"
$copies = @($desktop, $laptop)
$laptopPort = Get-FreePort
$folder = Join-Path ([IO.Path]::GetTempPath()) "seam-drive-$PID"
$report = Join-Path $folder 'window.json'
$control, $alt, $shift, $escape = 0x11, 0x12, 0x10, 0x1B

function Start-Laptop { Start-Program $app @('--instance', $laptop, '--name', $laptop, '--listen', "127.0.0.1:$laptopPort") }

function Get-PointerComputer([string] $Copy) {
    $list = & $seam computers --json --instance $Copy | ConvertFrom-Json
    if ($list.this_computer.has_shared_pointer) { return $list.this_computer.name }
    ($list.paired | Where-Object has_shared_pointer).name
}

function Move-Mouse([int] $X, [int] $Y) {
    [Seam.Display]::MoveMouseTo($X, $Y)
    Start-Sleep -Milliseconds 60
}

function Send-ToLaptop {
    Move-Mouse 1700 540
    Move-Mouse 1919 540
    Wait-Until 'shared pointer on the laptop' { (Get-PointerComputer $desktop) -eq $laptop } -Seconds 3
}

try {
    $null = New-Item -ItemType Directory -Path $folder
    $desktopFolder = Join-Path $env:LOCALAPPDATA "Seam/$desktop"
    $null = New-Item -ItemType Directory -Path $desktopFolder
    Set-Content -LiteralPath (Join-Path $desktopFolder 'config.toml') -Value "[agents]`nstop_hotkey = `"ctrl+alt+shift+f12`""
    $null = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
    $laptopApp = Start-Laptop
    Wait-Until 'both apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }
    Connect-Copies $desktop $laptop "127.0.0.1:$laptopPort"
    Assert-Equal 'Sharing the mouse and keyboard is off' (& $seam sharing --instance $desktop) 'sharing at first'
    $refusal = (& $seam check $laptop share --instance $desktop 2>&1) -join ' '
    Assert-Equal $true ($refusal -match 'does not let this computer share its mouse, keyboard and clipboard with it') 'sharing needing approval'

    if ($isAdministrator -and $env:CI) {
        Set-Display 1920 1080 100
        Initialize-Question
        & $service install --instance $laptop
        $null = & $seam layout main $desktop --instance $desktop
        $null = & $seam layout move $laptop right-of $desktop --instance $desktop
        Copy-Item -LiteralPath "$env:SystemRoot/System32/ping.exe" -Destination (Join-Path $folder 'synergy-core.exe')
        $pretend = Start-Program (Join-Path $folder 'synergy-core.exe') @('-t', '127.0.0.1')
        $refusal = (& $seam sharing on --instance $desktop 2>&1) -join ' '
        Assert-Equal $true ($refusal -match 'Synergy is running here') 'turning it on beside Synergy refused'
        Stop-Process -InputObject $pretend
        $pretend.WaitForExit()

        $null = & $seam sharing on --instance $laptop
        Wait-Until 'sharing on everywhere' { (& $seam sharing --instance $desktop) -eq 'Sharing the mouse and keyboard is on' } -Seconds 5
        Start-Sleep -Seconds 3
        Move-Mouse 1700 540
        Move-Mouse 1919 540
        Assert-Equal '1919,540' ([Seam.Display]::PointerPlace()) 'pointer at the edge without approval'

        $null = Invoke-Allow $desktop $laptop @('share') $true
        $null = Start-Program 'pwsh' @('-NoProfile', '-File', "`"$(Join-Path $PSScriptRoot 'test-window.ps1')`"", '-Title', "`"Seam test $PID`"", '-Report', "`"$report`"", '-Left', '700', '-Top', '300', '-Seconds', '240')
        Wait-Until 'test window open' { Test-Path -LiteralPath $report } -Seconds 20
        Start-Sleep -Seconds 3

        Send-ToLaptop
        Assert-Equal $laptop (Get-PointerComputer $laptop) 'where the laptop says the pointer is'
        $x, $y = [Seam.Display]::PointerPlace().Split(',') | ForEach-Object { [int] $_ }
        Assert-Equal $true ($x -lt 20 -and [Math]::Abs($y - 540) -lt 12) "pointer coming in at the left side at the same height: $x,$y"

        $delays = 1..60 | ForEach-Object { [Seam.Display]::MillisecondsToFollow(400 + 10 * $_, 700); Start-Sleep -Milliseconds 10 } | Sort-Object
        Assert-Equal $true ($delays[30] -lt 15) ("pointer following on the other side, median {0:n1} ms, slowest {1:n1} ms" -f $delays[30], $delays[-1])

        $noteX, $noteY = [Seam.Display]::CenterOf([IntPtr] (Read-Report $report).noteHandle).Split(',') | ForEach-Object { [int] $_ }
        Move-Mouse $noteX $noteY
        [Seam.Display]::PressMouse($true)
        [Seam.Display]::PressMouse($false)
        Start-Sleep -Milliseconds 200
        foreach ($key in 0x48, 0x45, 0x4A) { [Seam.Display]::PressTogether($key) }
        [Seam.Display]::PressTogether($shift, 0x41)
        Wait-Until 'text typed once on the other side' { (Read-Report $report).text -ceq 'hejA' }
        $saveX, $saveY = [Seam.Display]::CenterOf([IntPtr] (Read-Report $report).saveHandle).Split(',') | ForEach-Object { [int] $_ }
        Move-Mouse $saveX $saveY
        [Seam.Display]::PressMouse($true)
        [Seam.Display]::PressMouse($false)
        Wait-Until 'one click on the other side' { (Read-Report $report).clicks -eq 1 }

        [Seam.Display]::PressTogether($control, $alt, $shift, $escape)
        Wait-Until 'stop hotkey stopping agents where the pointer is' { (& $seam status --json --instance $laptop | ConvertFrom-Json).this_computer.agents_are_stopped }
        Assert-Equal $false (& $seam status --json --instance $desktop | ConvertFrom-Json).this_computer.agents_are_stopped 'agents stopped on the main computer'
        $people = & $seam computers --json --instance $laptop | ConvertFrom-Json
        Assert-Equal 'active' $people.this_computer.person.state 'person on the laptop'

        Move-Mouse 300 540
        Move-Mouse 0 540
        Wait-Until 'shared pointer back on the desktop' { (Get-PointerComputer $desktop) -eq $desktop } -Seconds 3
        $x = [int] [Seam.Display]::PointerPlace().Split(',')[0]
        Assert-Equal $true ($x -gt 1900) "pointer coming home at the right side: $x"

        Send-ToLaptop
        $null = & $seam deny $desktop share --instance $laptop
        Wait-Until 'shared pointer home after the approval was taken away' { (Get-PointerComputer $desktop) -eq $desktop } -Seconds 4

        $null = Invoke-Allow $desktop $laptop @('share') $true
        Start-Sleep -Seconds 4
        Send-ToLaptop
        [Seam.Display]::HoldKey($shift, $true)
        Stop-Process -InputObject $laptopApp
        Wait-Until 'shared pointer home after the laptop was lost' { (Get-PointerComputer $desktop) -eq $desktop } -Seconds 14
        [Seam.Display]::HoldKey($shift, $false)
        Start-Sleep -Milliseconds 300
        Assert-Equal $false ([Seam.Display]::IsHeld($shift)) 'shift left down'

        $null = & $seam sharing off --instance $desktop
        Assert-Equal 'Sharing the mouse and keyboard is off' (& $seam sharing --instance $desktop) 'sharing after turning it off'
    }
    else { Write-Output 'skip  crossing, because only CI may take over the mouse' }
}
finally {
    Stop-Started
    Remove-AppData $copies
    if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
    if ($isAdministrator) { & $service uninstall --instance $laptop }
}
exit 0
