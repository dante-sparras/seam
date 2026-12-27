#requires -Version 7.0
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

. (Join-Path $PSScriptRoot 'driving.ps1')
. (Join-Path $PSScriptRoot 'display.ps1')
. (Join-Path $PSScriptRoot 'report.ps1')
& (Join-Path $PSScriptRoot 'fetch-cua-driver.ps1') -To (Join-Path $programs 'cua-driver')

$desktop = "drive-$PID-desktop"
$laptop = "drive-$PID-laptop"
$copies = @($desktop, $laptop)
$laptopPort = Get-FreePort
$folder = Join-Path ([IO.Path]::GetTempPath()) "seam-drive-$PID"
$agentBefore = $env:SEAM_AGENT
$env:SEAM_AGENT = 'Claude'
$onLaptop = @('--on', $laptop, '--instance', $desktop)

function Open-TestWindow([string] $Name, [int] $Left, [int] $Top = 80) {
    $title = "Seam test $PID $Name"
    $report = Join-Path $folder "$Name.json"
    $arguments = @('-NoProfile', '-File', "`"$(Join-Path $PSScriptRoot 'test-window.ps1')`"", '-Title', "`"$title`"", '-Report', "`"$report`"", '-Left', $Left, '-Top', $Top, '-Seconds', 120)
    $null = Start-Program 'pwsh' $arguments
    $null = Wait-Until "test window $Name open" { Test-Path -LiteralPath $report } -Seconds 20
    [pscustomobject]@{ Title = $title; Report = $report }
}

function Get-Report($Window) { Read-Report $Window.Report }

function Get-ElementId([string[]] $Tree, [string] $Name) {
    $row = @($Tree -match "- \[s[0-9a-f]+:\d+\] \w+ `"$Name`"")
    if ($row.Count -ne 1) { throw "There are $($row.Count) elements named $Name in: $Tree" }
    [regex]::Match($row[0], '\[(s[0-9a-f]+:\d+)\]').Groups[1].Value
}

function Assert-Works([string] $Agent, $Window, [string] $When) {
    $env:SEAM_AGENT = $Agent
    $listed = (& $seam windows @onLaptop --json | ConvertFrom-Json).windows | Where-Object title -EQ $Window.Title
    $tree = & $seam elements @onLaptop --window $listed.id
    $clicks = (Get-Report $Window).clicks

    $said = "$Agent says åäö $When" | & $seam type @onLaptop --element (Get-ElementId $tree 'Note')
    Assert-Equal 'Done, and seen to work' $said "answer to typing as $Agent $When"
    Wait-Until "text of $Agent in the window $When" { (Get-Report $Window).text.Trim() -eq "$Agent says åäö $When" }

    $null = & $seam click @onLaptop --element (Get-ElementId $tree 'Save')
    Wait-Until "click on the element $When" { (Get-Report $Window).clicks -eq $clicks + 1 }

    [Seam.Display]::UsePhysicalPixels()
    $null = & $seam click @onLaptop --at ([Seam.Display]::CenterOf([IntPtr] (Get-Report $Window).saveHandle))
    Assert-Equal 0 $LASTEXITCODE "exit code of a click at a position $When"
    Wait-Until "click at a position $When" { (Get-Report $Window).clicks -eq $clicks + 2 }

    $null = & $seam press @onLaptop --window $listed.id f5
    Wait-Until "key $When" { (Get-Report $Window).key -eq 'F5' }

    $first = (Get-Report $Window).firstLine
    $null = & $seam scroll @onLaptop --element (Get-ElementId $tree 'Lines') down
    Wait-Until "list scrolled $When" { (Get-Report $Window).firstLine -gt $first }
}

try {
    $null = New-Item -ItemType Directory -Path $folder
    $null = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
    $laptopApp = Start-Program $app @('--instance', $laptop, '--name', $laptop, '--listen', "127.0.0.1:$laptopPort")
    Wait-Until 'both apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }
    Connect-Copies $desktop $laptop "127.0.0.1:$laptopPort"

    $refusal = (& $seam windows @onLaptop 2>&1) -join ' '
    Assert-Equal $true ($refusal -match 'does not let this computer see it') 'listing windows refused without see'
    $refusal = (& $seam click @onLaptop --at 1,1 2>&1) -join ' '
    Assert-Equal $true ($refusal -match 'does not let this computer control it') 'click refused without control'

    if ($isAdministrator) {
        if ($env:CI) { Set-Display 1920 1080 100 }
        Initialize-Question
        & $service install --instance $laptop
        $null = Invoke-Allow $desktop $laptop @('see') $true
        $refusal = (& $seam click @onLaptop --at 1,1 2>&1) -join ' '
        Assert-Equal $true ($refusal -match 'does not let this computer control it') 'click refused with only see'
        $null = Invoke-Allow $desktop $laptop @('control') $true

        $inUse = Open-TestWindow 'in-use' 860
        $windows = @((Open-TestWindow 'one' 60), (Open-TestWindow 'two' 460))
        [Seam.Display]::Focus([IntPtr] (Get-Report $inUse).handle)
        [Seam.Display]::MovePointer(700, 600)
        $before = [Seam.Display]::PointerAndFocus()
        [Seam.Display]::StartWatching()
        try {
            Assert-Works 'Claude' $windows[0] 'at 100%'
            Assert-Works 'Codex' $windows[1] 'at 100%'
            if ($env:CI) {
                cargo test --quiet -p seam-control --test background -- --ignored
                Assert-Equal 0 $LASTEXITCODE 'exit code of two agents working at once'
            }
        }
        finally { $seen = [Seam.Display]::StopWatching() }
        Assert-Equal $before ($seen -join ' then ') 'pointer and focused window the whole time'
        Assert-Equal '' (Get-Report $inUse).text 'text in the window that the person uses'

        $outside = (& $seam click @onLaptop --at 99999,1 2>&1) -join ' '
        Assert-Equal $true ($outside -match 'monitor 1 has only') 'position outside the monitor being named'
        $gone = (& $seam elements @onLaptop --window 4000000000 2>&1) -join ' '
        Assert-Equal $true ($gone -match 'there is no window 4000000000') 'window that is not there being named'

        $drivers = @(Get-CimInstance Win32_Process -Filter "Name = 'cua-driver.exe' AND ParentProcessId = $($laptopApp.Id)")
        Assert-Equal 2 $drivers.Count 'cua-driver programs, one for each agent'
        Assert-Equal (Join-Path $programs 'cua-driver\cua-driver.exe') $drivers[0].ExecutablePath 'cua-driver being the pinned copy'

        if ($env:CI) {
            Set-Display 1920 1080 150
            $scaled = Open-TestWindow 'scaled' 60 400
            Assert-Works 'Claude' $scaled 'at 150%'
            $env:SEAM_AGENT = 'Newcomer'
            $listed = (& $seam windows @onLaptop --json | ConvertFrom-Json).windows | Where-Object title -EQ $scaled.Title
            $tree = & $seam elements @onLaptop --window $listed.id
            $null = & $seam click @onLaptop --element (Get-ElementId $tree 'Save')
            Start-Sleep -Milliseconds 700
            & $seam screenshot @onLaptop --to (Join-Path $PSScriptRoot '../target/agents-at-work.png')
        }
        else { Write-Output 'skip  a scaled monitor, because only CI may change the display' }

        Stop-Process -InputObject $laptopApp
        Wait-Until 'cua-driver ending with the app' { -not (Get-Process -Id $drivers[0].ProcessId -ErrorAction SilentlyContinue) }
    }
    else { Write-Output 'skip  controlling windows, because allowing it needs an administrator' }
}
finally {
    $env:SEAM_AGENT = $agentBefore
    Stop-Started
    Remove-AppData $copies
    if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
    if ($isAdministrator) { & $service uninstall --instance $laptop }
}
exit 0
