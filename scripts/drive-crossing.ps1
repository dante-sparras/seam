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

function Get-Crossing([string] $Copy) { & $seam crossing --json --instance $Copy | ConvertFrom-Json }

function Wait-UntilEqual([string] $When) {
    Wait-Until "crossing the same on both $When" { (Get-Crossing $desktop | ConvertTo-Json -Depth 8) -eq (Get-Crossing $laptop | ConvertTo-Json -Depth 8) } -Seconds 5
}

function Get-Refusal([string[]] $Words) { (& $seam crossing @Words --instance $desktop 2>&1) -join ' ' }

try {
    $null = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
    $laptopApp = Start-Laptop
    Wait-Until 'both apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }
    $usual = Get-Crossing $desktop
    Assert-Equal '0 False scrolllock 0 True' "$($usual.delay_milliseconds) $($usual.needs_double_tap) $($usual.lock_key) $($usual.hotkeys.Count) $($usual.shares_clipboard)" 'crossing at first'

    Connect-Copies $desktop $laptop "127.0.0.1:$laptopPort"
    $null = & $seam crossing delay 250 --instance $laptop
    Wait-Until 'delay reaching the other computer' { (Get-Crossing $desktop).delay_milliseconds -eq 250 } -Seconds 5
    $null = & $seam crossing double-tap on --instance $desktop
    $null = & $seam crossing lock-key ctrl+pause --instance $desktop
    $null = & $seam crossing clipboard off --instance $desktop
    $null = & $seam crossing hotkey ctrl+alt+right right --instance $desktop
    $words = & $seam crossing hotkey ctrl+alt+f9 $laptop --instance $desktop
    Assert-Equal $true ("Hotkey:      ctrl+alt+f9 crosses to $laptop" -in $words) 'hotkey to a computer in words'
    Wait-UntilEqual 'after changing everything'

    Assert-Equal $true ((Get-Refusal 'hotkey', 'shift+a', 'left') -match 'needs at least one of ctrl, alt and win') 'hotkey that is needed for typing refused'
    Assert-Equal $true ((Get-Refusal 'hotkey', 'ctrl+alt+a', 'nowhere') -match 'not nowhere') 'hotkey to an unknown computer refused'
    Assert-Equal $true ((Get-Refusal 'delay', '5000') -match 'at most 2000 milliseconds') 'delay that is too long refused'

    Stop-Process -InputObject $laptopApp
    $laptopApp.WaitForExit()
    $null = & $seam crossing hotkey ctrl+alt+right none --instance $desktop
    $null = & $seam crossing lock-key none --instance $desktop
    $laptopApp = Start-Laptop
    Wait-Until 'laptop back' { (& $seam status --json --instance $laptop | ConvertFrom-Json).app.state -eq 'running' }
    Wait-UntilEqual 'after one was away'
    $after = Get-Crossing $laptop
    Assert-Equal '1 True' "$($after.hotkeys.Count) $($null -eq $after.lock_key)" 'hotkeys left and no lock key'
}
finally {
    Stop-Started
    Remove-AppData $copies
}
exit 0
