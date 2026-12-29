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
$onLaptop = @('--on', $laptop, '--agent', 'Claude', '--instance', $desktop)
$ctrl, $alt, $shift, $escape = 0x11, 0x12, 0x10, 0x1B
$usual = 'ctrl+alt+shift+escape'
$notThePersonsOwn = 'ctrl+alt+shift+f11'
$secret = 'correct horse battery staple'

function Start-Laptop {
    Start-Program $app @('--instance', $laptop, '--name', $laptop, '--listen', "127.0.0.1:$laptopPort")
}

function Get-AgentsLine { (@(& $seam status --instance $laptop) -match '^Agents:')[0] -replace '^Agents:\s+', '' }

function Get-SaveButton {
    $window = (& $seam windows @onLaptop --json | ConvertFrom-Json).windows | Where-Object title -EQ "Seam test $PID"
    $row = @((& $seam elements @onLaptop --window $window.id) -match '"Save"')[0]
    [regex]::Match($row, '\[(s[0-9a-f]+:\d+)\]').Groups[1].Value
}

try {
    $null = New-Item -ItemType Directory -Path $folder
    $ownFolder = Join-Path $env:LOCALAPPDATA "Seam/$desktop"
    $null = New-Item -ItemType Directory -Path $ownFolder
    Set-Content -LiteralPath (Join-Path $ownFolder 'config.toml') -Value "[agents]`nstop_hotkey = `"ctrl+alt+shift+f12`""
    if (-not $env:CI) {
        $laptopFolder = Join-Path $env:LOCALAPPDATA "Seam/$laptop"
        $null = New-Item -ItemType Directory -Path $laptopFolder
        Set-Content -LiteralPath (Join-Path $laptopFolder 'config.toml') -Value "[agents]`nstop_hotkey = `"$notThePersonsOwn`""
    }
    $null = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
    $laptopApp = Start-Laptop
    Wait-Until 'both apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }
    Wait-Until 'stop hotkey in the status' { (Get-AgentsLine) -eq "may work. $($env:CI ? $usual : $notThePersonsOwn) stops them" }
    Assert-Equal 'No agent has used this computer' (& $seam log --instance $laptop) 'log before any agent'

    if ($isAdministrator -and $env:CI) {
        Set-Display 1920 1080 100
        & (Join-Path $PSScriptRoot 'fetch-cua-driver.ps1') -To (Join-Path $programs 'cua-driver')
        Connect-Copies $desktop $laptop "127.0.0.1:$laptopPort"
        Initialize-Question
        & $service install --instance $laptop
        $null = Invoke-Allow $desktop $laptop @('see', 'control') $true
        $null = Start-Program 'pwsh' @('-NoProfile', '-File', "`"$(Join-Path $PSScriptRoot 'test-window.ps1')`"", '-Title', "`"Seam test $PID`"", '-Report', "`"$report`"", '-Seconds', '240')
        Wait-Until 'test window open' { Test-Path -LiteralPath $report } -Seconds 20
        [Seam.Display]::Focus([IntPtr] (Read-Report $report).handle)
        $before = [Seam.Display]::PointerAndFocus()

        $sign = "ctrl+alt+shift+escape stops agents. `"Claude`" on `"$desktop`" is using this computer"
        Assert-Equal $false ([Seam.Display]::ShowsSign($sign)) 'sign before an agent acts'
        & $seam click @onLaptop --element (Get-SaveButton)
        Assert-Equal $true ([Seam.Display]::ShowsSign($sign)) 'sign while an agent acts'
        Assert-Equal $before ([Seam.Display]::PointerAndFocus()) 'pointer and focus with the sign'
        Assert-Equal $false ([Seam.Display]::SignIsHit($sign)) 'sign getting in the way of a click'
        Assert-Equal 32 ([Seam.Display]::HeightOfSign($sign)) 'height of the sign at 100%'
        $picture = [Drawing.Bitmap]::new(1920, 300)
        [Drawing.Graphics]::FromImage($picture).CopyFromScreen(0, 0, 0, 0, $picture.Size)
        $picture.Save((Join-Path $PSScriptRoot '../target/sign.png'))
        Wait-Until 'sign gone after the agent' { -not [Seam.Display]::ShowsSign($sign) } -Seconds 6

        $secret | & $seam real type --wait 10 @onLaptop
        Assert-Equal 0 $LASTEXITCODE 'exit code of typing something secret'

        $refused = (& $seam real press 'shift+ctrl+alt+esc' @onLaptop 2>&1) -join ' '
        Assert-Equal $true ($refused -match 'only the person may press the stop hotkey') 'agent refused the stop hotkey'

        [Seam.Display]::TouchMouse(0)
        $start = [Diagnostics.ProcessStartInfo]::new($seam)
        foreach ($argument in @('real', 'type', '--wait', '60', $secret) + $onLaptop) { $start.ArgumentList.Add($argument) }
        $start.RedirectStandardError = $true
        $waiting = [Diagnostics.Process]::Start($start)
        $started.Add($waiting)
        Start-Sleep -Seconds 1
        [Seam.Display]::PressTogether($ctrl, $alt, $shift, $escape)
        Assert-Equal $true $waiting.WaitForExit(2000) 'waiting agent ending right after the hotkey'
        Assert-Equal $true ($waiting.StandardError.ReadToEnd() -match 'has stopped all agents') 'reason given to the waiting agent'
        Assert-Equal $true ([Seam.Display]::ShowsSign('Agents are stopped. ctrl+alt+shift+escape lets them back')) 'sign saying that agents are stopped'

        $clicks = (Read-Report $report).clicks
        $null = & $seam click @onLaptop --at '100,100' 2>&1
        Assert-Equal $true ([Seam.Display]::ShowsSign('Agents are stopped. ctrl+alt+shift+escape lets them back')) 'sign still saying so after an agent tried'
        foreach ($command in @(@('windows'), @('screenshot', '--to', (Join-Path $folder 'no.png')), @('click', '--at', '100,100'), @('real', 'press', 'f24'))) {
            $refused = (& $seam @command @onLaptop 2>&1) -join ' '
            Assert-Equal $true ($refused -match 'has stopped all agents') "'$($command -join ' ')' refused after the hotkey"
        }
        Stop-Process -InputObject $laptopApp
        $laptopApp.WaitForExit()
        $laptopApp = Start-Laptop
        Wait-Until 'both connected after a restart' { (Get-Connections $desktop) -eq "$laptop=True" }
        Assert-Equal 'stopped. ctrl+alt+shift+escape lets them back' (Get-AgentsLine) 'agents after a restart'
        $refused = (& $seam windows @onLaptop 2>&1) -join ' '
        Assert-Equal $true ($refused -match 'has stopped all agents') 'agent refused after a restart'

        [Seam.Display]::PressTogether($ctrl, $alt, $shift, $escape)
        Wait-Until 'agents let back by the same hotkey' { (Get-AgentsLine) -like 'may work*' }
        Assert-Equal $clicks (Read-Report $report).clicks 'clicks while agents were stopped'
        & $seam click @onLaptop --element (Get-SaveButton)
        Wait-Until 'click after agents were let back' { (Read-Report $report).clicks -eq $clicks + 1 }

        Wait-Until 'sign gone before the scaling changes' { -not [Seam.Display]::ShowsSign($sign) } -Seconds 8
        Set-Display 1920 1080 150
        & $seam click @onLaptop --element (Get-SaveButton)
        Assert-Equal 48 ([Seam.Display]::HeightOfSign($sign)) 'height of the sign at 150%'

        $log = @(& $seam log --last 100 --json --instance $laptop)
        Assert-Equal $false (($log -join "`n") -match 'horse') 'secret text in the log'
        $lines = $log | ConvertFrom-Json
        Assert-Equal $true (@($lines | Where-Object { $_.action -eq 'really type' -and $_.result -eq 'sent' }).Count -eq 1) 'typing being logged'
        Assert-Equal $true (@($lines | Where-Object result -EQ 'stopped by the person').Count -eq 3) 'the stopped action and one refusal per start being logged'
        Assert-Equal 0 @($lines | Where-Object result -EQ 'started').Count 'actions without an end in the log'
        Assert-Equal "Claude $desktop" "$($lines[0].agent) $($lines[0].computer)" 'agent and computer in the log'
        Assert-Equal $true ((& $seam log --last 1 --instance $laptop) -match "^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d  Claude on ${desktop}: click, element s") 'line for a person'
    }
    else { Write-Output 'skip  the sign and the hotkey, because only CI may press keys' }
}
finally {
    Stop-Started
    Remove-AppData $copies
    if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
    if ($isAdministrator) { & $service uninstall --instance $laptop }
}
exit 0
