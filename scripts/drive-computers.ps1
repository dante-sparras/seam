#requires -Version 7.0
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

. (Join-Path $PSScriptRoot 'driving.ps1')
. (Join-Path $PSScriptRoot 'display.ps1')

$desktop = "drive-$PID-desktop"
$laptop = "drive-$PID-laptop"
$copies = @($desktop, $laptop)
$laptopPort = Get-FreePort
$markOfAnAgent = 0x5EA3A6E7

function Get-List { & $seam computers --json --instance $desktop | ConvertFrom-Json }

try {
    $null = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
    $laptopApp = Start-Program $app @('--instance', $laptop, '--name', $laptop, '--listen', "127.0.0.1:$laptopPort")
    Wait-Until 'both apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }

    $alone = Get-List
    Assert-Equal $desktop $alone.this_computer.name 'name of this computer'
    Assert-Equal $true $alone.this_computer.has_shared_pointer 'pointer on this computer when it is alone'
    Assert-Equal $true ($alone.this_computer.person.state -in 'active', 'idle') 'person on this computer being known'

    Connect-Copies $desktop $laptop "127.0.0.1:$laptopPort"
    $other = (Get-List).paired[0]
    Assert-Equal 'unknown' $other.person.state 'person on a computer that does not allow see'
    Assert-Equal $true ($other.person.problem -match "seam allow `"$desktop`" see") 'problem saying what to run'
    Assert-Equal $false ($other.has_shared_pointer -eq $true) 'pointer on a computer that does not allow see'

    if ($isAdministrator -and $env:CI) {
        cargo test --quiet -p seam-input --test listening -- --ignored
        Assert-Equal 0 $LASTEXITCODE 'exit code of telling an agent from the person'

        Initialize-Question
        & $service install --instance $laptop
        $null = Invoke-Allow $desktop $laptop @('see', 'control') $true
        & (Join-Path $PSScriptRoot 'fetch-cua-driver.ps1') -To (Join-Path $programs 'cua-driver')
        $title = "Seam test $PID"
        $report = Join-Path ([IO.Path]::GetTempPath()) "seam-drive-$PID.json"
        $null = Start-Program 'pwsh' @('-NoProfile', '-File', "`"$(Join-Path $PSScriptRoot 'test-window.ps1')`"", '-Title', "`"$title`"", '-Report', "`"$report`"")
        Wait-Until 'test window open' { Test-Path -LiteralPath $report } -Seconds 20
        Wait-Until 'person idle on both computers' {
            $list = Get-List
            $list.this_computer.person.state -eq 'idle' -and $list.paired[0].person.state -eq 'idle'
        }
        [Seam.Display]::TouchMouse($markOfAnAgent)
        Start-Sleep -Milliseconds 500
        Assert-Equal 'idle' (Get-List).paired[0].person.state 'person after an agent used the mouse'
        $agent = @('--on', $laptop, '--agent', 'Claude', '--instance', $desktop)
        $window = (& $seam windows @agent --json | ConvertFrom-Json).windows | Where-Object title -EQ $title
        $save = [regex]::Match(((& $seam elements @agent --window $window.id) -match '"Save"')[0], '\[(s[0-9a-f]+:\d+)\]').Groups[1].Value
        foreach ($way in @(@('--button', 'left'), @('--button', 'right'), @('--double'))) {
            $null = & $seam click @agent --element $save @way
        }
        Start-Sleep -Milliseconds 600
        Assert-Equal 'idle' (Get-List).paired[0].person.state 'person after an agent clicked in the background'
        [Seam.Display]::TouchMouse(0)
        Wait-Until 'person active after using the mouse' { (Get-List).paired[0].person.state -eq 'active' } -Seconds 2
        $lines = @(& $seam computers --instance $desktop)
        Assert-Equal $true ($lines[0] -match "^$desktop, this computer: person active") 'line of this computer'
        Assert-Equal $true ($lines[1] -match "^${laptop}: connected, may do nothing to this computer, person active") 'line of the laptop'
        Assert-Equal 1 @($lines -match 'has the shared pointer').Count 'computers with the pointer'
    }
    else { Write-Output 'skip  a person coming and going, because only CI has nobody at the computer' }

    Stop-Process -InputObject $laptopApp
    Wait-Until 'person unknown on a computer that is gone' { (Get-List).paired[0].person.problem -match 'is not connected' } -Seconds 15
}
finally {
    Stop-Started
    Remove-AppData $copies
    if (Test-Path Variable:report) { Remove-Item -LiteralPath $report -ErrorAction SilentlyContinue }
    if ($isAdministrator) { & $service uninstall --instance $laptop }
}
exit 0
