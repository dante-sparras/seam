#requires -Version 7.0
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

. (Join-Path $PSScriptRoot 'driving.ps1')

$desktop = "drive-$PID-desktop"
$laptop = "drive-$PID-laptop"
$copies = @($desktop, $laptop)
$laptopPort = Get-FreePort

function Start-Laptop { Start-Program $app @('--instance', $laptop, '--name', $laptop, '--listen', "127.0.0.1:$laptopPort") }

function Get-Layout([string] $Copy) { & $seam layout --json --instance $Copy | ConvertFrom-Json -AsHashtable }

function Get-Both { ($copies | ForEach-Object { Get-Layout $_ | ConvertTo-Json -Depth 8 -Compress }) | Sort-Object -Unique }

function Wait-UntilEqual([string] $When) { Wait-Until "layout the same on both $When" { @(Get-Both).Count -eq 1 -and (Get-Layout $desktop).computers.Count -eq 2 } -Seconds 5 }

function Get-Place([string] $Name) { (Get-Layout $desktop).computers.Values | Where-Object name -EQ $Name }

try {
    $null = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
    $laptopApp = Start-Laptop
    Wait-Until 'both apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }
    Wait-Until 'a computer in its own layout' { (Get-Layout $desktop).computers.Count -eq 1 }
    Assert-Equal $true ((& $seam layout --instance $desktop) -match 'No main computer is chosen')[0].StartsWith('No main') 'nobody being the main computer at first'

    Connect-Copies $desktop $laptop "127.0.0.1:$laptopPort"
    Wait-UntilEqual 'after pairing'
    $size = (Get-Place $desktop).monitors[0].millimeters
    Assert-Equal $true ($size.width -gt 100 -and $size.width -lt 5000) "width of a monitor in millimeters being plausible: $($size.width)"
    $words = & $seam layout --instance $desktop
    Assert-Equal $true (@($words -match "^  (drive-$PID-laptop|drive-$PID-desktop) is to the (left|right), along \d+ cm").Count -ge 2) 'where the computers touch'

    $null = & $seam layout main $desktop --instance $laptop
    Wait-UntilEqual 'after choosing the main computer on the other one'
    Assert-Equal "${desktop}, main computer" (@(& $seam layout --instance $desktop) -match "^$desktop")[0].Split(':')[0] 'main computer'

    $null = & $seam layout move $laptop above $desktop --instance $desktop
    Wait-UntilEqual 'after moving a computer'
    Assert-Equal $true ((Get-Place $laptop).top -lt (Get-Place $desktop).top) 'laptop above the desktop'
    $moved = & $seam layout move $laptop --at 99999,-3 --json --instance $desktop | ConvertFrom-Json -AsHashtable
    $own, $other = ($moved.computers.Values | Where-Object name -EQ $laptop), ($moved.computers.Values | Where-Object name -EQ $desktop)
    $right = ($other.monitors | ForEach-Object { $other.left + $_.millimeters.left + $_.millimeters.width } | Measure-Object -Maximum).Maximum
    Assert-Equal $right $own.left 'computer that was thrown far away touching the other one'

    $refused = (& $seam layout leave-out $desktop --instance $desktop 2>&1) -join ' '
    Assert-Equal $true ($refused -match 'the main computer cannot be left out') 'leaving out the main computer refused'
    $refused = (& $seam layout main nobody --instance $desktop 2>&1) -join ' '
    Assert-Equal $true ($refused -match 'no computer in the layout is named nobody') 'unknown computer refused'

    Stop-Process -InputObject $laptopApp
    $laptopApp.WaitForExit()
    $null = & $seam layout leave-out $laptop --instance $desktop
    $null = & $seam layout move $laptop left-of $desktop --instance $desktop
    $laptopApp = Start-Laptop
    Wait-Until 'both connected again' { (Get-Connections $desktop) -eq "$laptop=True" -and (Get-Connections $laptop) -eq "$desktop=True" }
    Wait-UntilEqual 'after a change while one was away'
    Assert-Equal $true (Get-Layout $laptop).computers.Values.Where({ $_.name -eq $laptop }).is_left_out 'laptop knowing that it is left out'

    $null = & $seam unpair $laptop --instance $desktop
    Assert-Equal 1 (Get-Layout $desktop).computers.Count 'computers in the layout after unpairing'
}
finally {
    Stop-Started
    Remove-AppData $copies
}
exit 0
