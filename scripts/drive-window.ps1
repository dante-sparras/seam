#requires -Version 7.0
[CmdletBinding()]
param([string] $Pictures = (Join-Path (Split-Path -Parent $PSScriptRoot) 'target/window'))

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not $env:CI) {
    Write-Output 'skip  the window, because it would open on the screen of the person'
    exit 0
}

. (Join-Path $PSScriptRoot 'driving.ps1')
. (Join-Path $PSScriptRoot 'display.ps1')

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes, System.Drawing

$here = "drive-$PID-here"
$other = "drive-$PID-other"
$third = "drive-$PID-third"
$copies = @($here, $other, $third)
$otherPort, $herePort = (Get-FreePort), (Get-FreePort)
$config = Join-Path $env:LOCALAPPDATA "Seam/$here/config.toml"
$fromOther = @('--on', $here, '--agent', 'Claude', '--instance', $other)
$element = [Windows.Automation.AutomationElement]
$left, $enter = 0x25, 0x0D

function Get-Window {
    $title = [Windows.Automation.PropertyCondition]::new($element::NameProperty, "Seam ($here) window")
    $element::RootElement.FindFirst('Children', $title)
}

function Find-Element([string] $Id) {
    $condition = [Windows.Automation.PropertyCondition]::new($element::AutomationIdProperty, $Id)
    (Get-Window).FindFirst('Descendants', $condition)
}

function Get-Element([string] $Id) {
    Wait-Until "$Id in the window" { $null -ne (Find-Element $Id) } | Out-Null
    Find-Element $Id
}

function Invoke-Button([string] $Id) {
    $button = Get-Element $Id
    Wait-Until "$Id ready to press" { (Find-Element $Id).Current.IsEnabled } | Out-Null
    $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
}

function Switch-Toggle([string] $Id) {
    $toggle = Get-Element $Id
    Wait-Until "$Id ready to switch" { (Find-Element $Id).Current.IsEnabled } | Out-Null
    $toggle.GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Toggle()
}

function Get-Toggle([string] $Id) {
    "$((Get-Element $Id).GetCurrentPattern([Windows.Automation.TogglePattern]::Pattern).Current.ToggleState)"
}

function Write-Field([string] $Id, [string] $Text) {
    (Get-Element $Id).GetCurrentPattern([Windows.Automation.ValuePattern]::Pattern).SetValue($Text)
}

function Open-Page([string] $Name) {
    (Get-Element "page-$Name").GetCurrentPattern([Windows.Automation.SelectionItemPattern]::Pattern).Select()
    Start-Sleep -Milliseconds 800
    Save-Picture $Name
}

function Save-Picture([string] $Name) {
    $area = (Get-Window).Current.BoundingRectangle
    $picture = [Drawing.Bitmap]::new([int] $area.Width, [int] $area.Height)
    $drawing = [Drawing.Graphics]::FromImage($picture)
    $drawing.CopyFromScreen([int] $area.X, [int] $area.Y, 0, 0, $picture.Size)
    $picture.Save((Join-Path $Pictures "$Name.png"))
}

function Get-MiddleOf([string] $Id) {
    $area = (Get-Element $Id).Current.BoundingRectangle
    [int] ($area.X + $area.Width / 2), [int] ($area.Y + $area.Height / 2)
}

function Get-Layout { & $seam layout --json --instance $here | ConvertFrom-Json -AsHashtable }

function Get-Place([string] $Name) { (Get-Layout).computers.Values | Where-Object name -EQ $Name }

function Get-Crossing([string] $Copy) { & $seam crossing --json --instance $Copy | ConvertFrom-Json }

function Test-Stopped([string] $Copy) { (& $seam status --json --instance $Copy | ConvertFrom-Json).this_computer.agents_are_stopped }

function Move-Block([string] $Name, [int] $ToX, [int] $ToY) {
    $x, $y = Get-MiddleOf "computer-$Name"
    [Seam.Display]::MoveMouseTo($x - 3, $y)
    [Seam.Display]::MoveMouseTo($x, $y)
    Start-Sleep -Milliseconds 200
    [Seam.Display]::PressMouse($true)
    foreach ($step in 1..25) {
        [Seam.Display]::MoveMouseTo($x + ($ToX - $x) * $step / 25, $y + ($ToY - $y) * $step / 25)
        Start-Sleep -Milliseconds 15
    }
    Start-Sleep -Milliseconds 200
    if ($ToY -ne $y) { Save-Picture 'dragging' }
    [Seam.Display]::PressMouse($false)
}

try {
    $null = New-Item -ItemType Directory -Path $Pictures, (Split-Path $config) -Force
    Set-Content -LiteralPath $config -Value "# mine`n[agents]`nidle_seconds = 5 # short"
    Set-Display 1920 1080 100
    Initialize-Question
    $hereApp = Start-Program $app @('--instance', $here, '--name', $here, '--listen', "127.0.0.1:$herePort")
    $null = Start-Program $app @('--instance', $other, '--name', $other, '--listen', "127.0.0.1:$otherPort")
    $null = Start-Program $app @('--instance', $third, '--name', $third, '--listen', '127.0.0.1:0')
    Wait-Until 'three apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }
    Connect-Copies $here $other "127.0.0.1:$otherPort"
    & $service install --instance $here

    & $seam window --instance $here
    Wait-Until 'window open' { $null -ne (Get-Window) } -Seconds 30
    $window = Get-Process -Id (Get-Window).Current.ProcessId
    $started.Add($window)
    [Seam.Display]::Focus([IntPtr] (Get-Window).Current.NativeWindowHandle)
    & $seam window --instance $here
    Start-Sleep -Seconds 3
    Assert-Equal 1 @(Get-Process -Name 'seam-window').Count 'windows after opening it again'

    Invoke-Button "choose-main-$here"
    Wait-Until 'main computer chosen in the window' { (Get-Layout).main -eq (& $seam status --json --instance $here | ConvertFrom-Json).this_computer.id }
    Wait-Until 'question about the main computer gone' { $null -eq (Find-Element "choose-main-$here") }

    $null = & $seam layout move $other right-of $here --instance $here
    Start-Sleep -Seconds 2
    $before = Get-Place $other
    $x, $y = Get-MiddleOf "computer-$here"
    Move-Block $other $x ($y - 110)
    Wait-Until 'block dropped on top of the other' { (Get-Place $other).top -lt (Get-Place $here).top } -Seconds 5
    Invoke-Button 'undo'
    Wait-Until 'undo bringing it back' { (Get-Place $other).left -eq $before.left -and (Get-Place $other).top -eq $before.top } -Seconds 5

    Start-Sleep -Seconds 1
    Move-Block $other (Get-MiddleOf "computer-$other")[0] (Get-MiddleOf "computer-$other")[1]
    Wait-Until 'name on the real monitors after a click' { [Seam.Display]::IsShown('SeamName', $other) } -Seconds 3
    Save-Picture 'name'
    Assert-Equal $before.left (Get-Place $other).left 'place after a click without a drag'

    (Get-Element "computer-$other").SetFocus()
    [Seam.Display]::PressTogether($left)
    Wait-Until 'block moved with the keyboard' { (Get-Place $other).left -ne $before.left } -Seconds 5

    Switch-Toggle 'crosses'
    Wait-Until 'computer left out' { (Get-Place $other).is_left_out } -Seconds 5
    Switch-Toggle 'share'
    Wait-Until 'sharing on' { (& $seam sharing --json --instance $other | ConvertFrom-Json).is_on } -Seconds 5
    Switch-Toggle 'share'
    Wait-Until 'sharing off' { -not (& $seam sharing --json --instance $other | ConvertFrom-Json).is_on } -Seconds 5

    Open-Page 'computers'
    foreach ($permission in 'see', 'control') {
        Switch-Toggle "$permission-$other"
        $null = Wait-Question $true
        Wait-Until "$permission allowed in the window" { (& $seam computers --json --instance $here | ConvertFrom-Json).paired[0].may -contains $permission }
        Start-Sleep -Seconds 1
    }
    Switch-Toggle "share-$other"
    $null = Wait-Question $false
    Wait-Until 'switch going back after a no' { (Get-Toggle "share-$other") -eq 'Off' }
    Wait-Until 'reason shown after a no' { $null -ne (Find-Element 'trouble') }

    [Seam.Display]::Focus([IntPtr] (Get-Window).Current.NativeWindowHandle)
    $listed = (& $seam windows @fromOther --json | ConvertFrom-Json).windows | Where-Object title -EQ "Seam ($here) window"
    Assert-Equal $true ($null -ne $listed) 'window being listed for agents'
    $x, $y = Get-MiddleOf 'pair-wait'
    foreach ($try in @('press', '--window', $listed.id, 'f5'), @('elements', '--window', $listed.id), @('click', '--at', "$x,$y"), @('real', 'click', '--at', "$x,$y", '--wait', '10'), @('real', 'press', 'tab', '--wait', '10')) {
        $refusal = (& $seam @try @fromOther 2>&1) -join ' '
        Assert-Equal $true ($refusal -match 'only the person') "agent refused to $($try[0..1] -join ' ') in the window: $refusal"
    }

    Invoke-Button 'pair-wait'
    Wait-Until 'waiting to pair' { (& $seam status --json --instance $here | ConvertFrom-Json).app.state -eq 'running' }
    Start-Sleep -Seconds 1
    $calling = Start-Pair $third @("127.0.0.1:$herePort", '--json')
    $code = (Read-Step $calling 'compare').code
    Wait-Until 'same code in the window' { $shown = Find-Element 'pairing-code'; $null -ne $shown -and ($shown.Current.Name -replace '\D') -eq ($code -replace '\D') }
    Save-Picture 'pairing'
    Invoke-Button 'codes-match'
    $calling.StandardInput.WriteLine('yes')
    Assert-Equal 0 (Wait-Exit $calling) 'pairing from the window'
    Wait-Until 'new computer in the window' { $null -ne (Find-Element "remove-$third") }
    Invoke-Button "remove-$third"
    Invoke-Button 'remove-yes'
    Wait-Until 'computer removed' { @((& $seam computers --json --instance $here | ConvertFrom-Json).paired).Count -eq 1 }

    Open-Page 'agents'
    Invoke-Button 'stop-here'
    Wait-Until 'agents stopped here' { Test-Stopped $here }
    Assert-Equal $false (Test-Stopped $other) 'agents stopped on the other computer too'
    Invoke-Button 'let-back'
    Wait-Until 'agents let back' { -not (Test-Stopped $here) }
    Invoke-Button 'stop-everywhere'
    Wait-Until 'agents stopped on both' { (Test-Stopped $here) -and (Test-Stopped $other) }
    Invoke-Button 'let-back'

    Open-Page 'settings'
    (Get-Element 'delay').GetCurrentPattern([Windows.Automation.RangeValuePattern]::Pattern).SetValue(250)
    Wait-Until 'delay on both computers' { (Get-Crossing $other).delay_milliseconds -eq 250 } -Seconds 5
    Switch-Toggle 'clipboard'
    Wait-Until 'clipboard kept apart on both' { -not (Get-Crossing $other).shares_clipboard } -Seconds 5
    Write-Field 'hotkey-keys' 'ctrl+alt+right'
    Invoke-Button 'add-hotkey'
    Wait-Until 'hotkey on both computers' { @((Get-Crossing $other).hotkeys).Count -eq 1 } -Seconds 5
    Write-Field 'stop-hotkey' 'ctrl+alt+shift+f12'
    Invoke-Button 'save-stop-hotkey'
    Wait-Until 'stop hotkey in the file' { (Get-Content -Raw -LiteralPath $config) -match 'stop_hotkey = "ctrl\+alt\+shift\+f12"' }
    Assert-Equal $true ((Get-Content -Raw -LiteralPath $config).StartsWith("# mine")) 'comment of the person kept'
    Save-Picture 'settings-changed'

    Stop-Process -InputObject $hereApp
    Start-Sleep -Seconds 3
    Assert-Equal $false $window.HasExited 'window ending with the app'
    Save-Picture 'not-running'
    $null = $window.CloseMainWindow()
    Assert-Equal $true $window.WaitForExit(8000) 'window closing'
}
finally {
    Stop-Started
    Remove-AppData $copies
    & $service uninstall --instance $here
}
exit 0
