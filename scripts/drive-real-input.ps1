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
$report = Join-Path ([IO.Path]::GetTempPath()) "seam-drive-$PID.json"
$onLaptop = @('--on', $laptop, '--agent', 'Claude', '--instance', $desktop)

function Start-Real([string[]] $Arguments) {
    $start = [Diagnostics.ProcessStartInfo]::new($seam)
    foreach ($argument in @('real') + $Arguments + $onLaptop) { $start.ArgumentList.Add($argument) }
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [Diagnostics.Process]::Start($start)
    $started.Add($process)
    $process
}

function Get-CenterOf([string] $Name) {
    [Seam.Display]::UsePhysicalPixels()
    [Seam.Display]::CenterOf([IntPtr] (Read-Report $report).$Name)
}

function Get-SettledCenterOf([string] $Name) {
    $before = ''
    while (($center = Get-CenterOf $Name) -ne $before) {
        $before = $center
        Start-Sleep -Milliseconds 700
    }
    $center
}

function Assert-ClickLands([string] $When) {
    $clicks = (Read-Report $report).clicks
    $center = Get-SettledCenterOf 'saveHandle'
    & $seam real click --at $center --wait 10 @onLaptop
    Assert-Equal 0 $LASTEXITCODE "exit code of a click $When"
    [Seam.Display]::UsePhysicalPixels()
    Assert-Equal $center ([Seam.Display]::PointerAndFocus() -split ' ')[0] "pointer being exactly there $When"
    Assert-Equal $center (Get-CenterOf 'saveHandle') "button still being there $When"
    $x, $y = $center -split ','
    Assert-Equal $true ([Seam.Display]::Hits([IntPtr] (Read-Report $report).saveHandle, $x, $y)) "button being on top there $When"
    Wait-Until "click $When" { (Read-Report $report).clicks -eq $clicks + 1 }
}

try {
    $null = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
    $null = Start-Program $app @('--instance', $laptop, '--name', $laptop, '--listen', "127.0.0.1:$laptopPort")
    Wait-Until 'both apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }
    Connect-Copies $desktop $laptop "127.0.0.1:$laptopPort"
    $refusal = (& $seam real press f24 @onLaptop 2>&1) -join ' '
    Assert-Equal $true ($refusal -match 'does not let this computer control it') 'real input refused without control'

    if ($isAdministrator -and $env:CI) {
        Set-Display 1920 1080 100
        Initialize-Question
        & $service install --instance $laptop
        $null = Invoke-Allow $desktop $laptop @('see', 'control') $true
        $null = Start-Program 'pwsh' @('-NoProfile', '-File', "`"$(Join-Path $PSScriptRoot 'test-window.ps1')`"", '-Title', "`"Seam test $PID`"", '-Report', "`"$report`"", '-Seconds', '240')
        Wait-Until 'test window open' { Test-Path -LiteralPath $report } -Seconds 20
        [Seam.Display]::Focus([IntPtr] (Read-Report $report).handle)

        $active = (& $seam real type 'too early' @onLaptop 2>&1) -join ' '
        Assert-Equal 1 $LASTEXITCODE 'exit code while the person is active'
        Assert-Equal $true ($active -match 'user is active') 'reason while the person is active'
        & $seam real click --at (Get-CenterOf 'noteHandle') --wait 10 @onLaptop
        Assert-Equal 0 $LASTEXITCODE 'exit code of a click after a wait'
        $text = 'Räksmörgås 🦐 <done>'
        $text | & $seam real type @onLaptop
        Assert-Equal 0 $LASTEXITCODE 'exit code of typing'
        Start-Sleep -Seconds 1
        Assert-Equal $text (Read-Report $report).text.Trim() 'typed text, with nothing from before'
        Assert-Equal 'idle' (& $seam computers --json --instance $desktop | ConvertFrom-Json).paired[0].person.state 'person after an agent typed'

        & $seam real press ctrl+a @onLaptop
        & $seam real type 'replaced' @onLaptop
        Wait-Until 'key combination that selected everything' { (Read-Report $report).text -eq 'replaced' }
        Assert-Equal 0 ([Seam.Display]::KeysHeld()) 'keys held after a combination'

        Assert-ClickLands 'at 100%'
        $clicks = (Read-Report $report).clicks
        & $seam real click --at (Get-CenterOf 'saveHandle') --double @onLaptop
        Wait-Until 'double click' { (Read-Report $report).clicks -eq $clicks + 2 }
        & $seam real scroll --at (Get-CenterOf 'listHandle') down @onLaptop
        Wait-Until 'list scrolled by the wheel' { (Read-Report $report).firstLine -gt 0 }

        $null = & $seam real click --at (Get-CenterOf 'noteHandle') @onLaptop
        $long = 'abcdefgh' * 500
        $typing = Start-Real @('type', $long)
        Wait-Until 'agent in the middle of typing' { (Read-Report $report).text.Length -gt 100 }
        [Seam.Display]::TouchMouse(0)
        Assert-Equal 1 (Wait-Exit $typing) 'exit code when the person takes over'
        Assert-Equal $true ($typing.StandardError.ReadToEnd() -match 'took over') 'reason when the person takes over'
        $timeForTheWindowToCatchUp = 1
        Start-Sleep -Seconds $timeForTheWindowToCatchUp
        $stopped = (Read-Report $report).text
        Start-Sleep -Seconds 5
        Assert-Equal $stopped.Length (Read-Report $report).text.Length 'length of the text long after the person took over'
        Assert-Equal $true ($stopped.Length -lt 1000) "text of $($stopped.Length) characters being cut short"
        Assert-Equal 0 ([Seam.Display]::KeysHeld()) 'keys held after the person took over'

        [Seam.Display]::TouchMouse(0)
        $waiting = Start-Real @('type', '--wait', '30', 'given up')
        Start-Sleep -Seconds 1
        Stop-Process -InputObject $waiting
        Start-Sleep -Seconds 5
        Assert-Equal $stopped.Length (Read-Report $report).text.Length 'length of the text after an agent gave up'

        $config = Join-Path $env:LOCALAPPDATA "Seam/$laptop/config.toml"
        Set-Content -LiteralPath $config -Value "[agents]`nidle_seconds = 30"
        $patient = (& $seam real press f24 @onLaptop 2>&1) -join ' '
        Assert-Equal $true ($patient -match 'user is active') 'longer idle time from the config file'
        Set-Content -LiteralPath $config -Value "[agents]`nidle_seconds = 0"
        $wrong = (& $seam real press f24 @onLaptop 2>&1) -join ' '
        Assert-Equal $true ($wrong -match 'config.toml is wrong: idle_seconds is 0') 'mistake in the config file being told'
        Assert-Equal $true (((& $seam status --instance $laptop) -join ' ') -match 'Config: .*idle_seconds is 0') 'mistake in the config file shown in the status'
        Remove-Item -LiteralPath $config

        Set-Display 1920 1080 150
        Assert-ClickLands 'at 150%'
    }
    else { Write-Output 'skip  using the real mouse and keyboard, because only CI may take them over' }
}
finally {
    Stop-Started
    Remove-AppData $copies
    Remove-Item -LiteralPath $report -ErrorAction SilentlyContinue
    if ($isAdministrator) { & $service uninstall --instance $laptop }
}
exit 0
