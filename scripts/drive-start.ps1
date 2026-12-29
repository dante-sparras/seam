#requires -Version 7.0
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

. (Join-Path $PSScriptRoot 'driving.ps1')
. (Join-Path $PSScriptRoot 'display.ps1')
. (Join-Path $PSScriptRoot 'job.ps1')

$desktop = "drive-$PID-desktop"
$laptop = "drive-$PID-laptop"
$copies = @($desktop, $laptop)
$desktopPort = Get-FreePort
$name = "Seam ($desktop)"
$config = Join-Path $env:LOCALAPPDATA "Seam/$desktop/config.toml"
$atSignIn = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$passedOn = @('--', '--name', $desktop, '--listen', "127.0.0.1:$desktopPort", '--tray-icon')

function Get-App([string] $Copy) { (& $seam status --json --instance $Copy | ConvertFrom-Json).app }

function Get-AtSignIn { (Get-ItemProperty -LiteralPath $atSignIn).PSObject.Properties | Where-Object Name -EQ $name | ForEach-Object Value }

function Get-Line([string] $Label) { (@(& $seam status --instance $desktop) -match "^${Label}:")[0] -replace "^${Label}:\s+", '' }

try {
    $marker = Join-Path ([IO.Path]::GetTempPath()) "seam-drive-$PID.go"
    $quoted = ($passedOn | ForEach-Object { "'$_'" }) -join ' '
    $command = "while (-not (Test-Path -LiteralPath '$marker')) { Start-Sleep -Milliseconds 50 }; & '$seam' start --instance $desktop $quoted; Start-Sleep -Seconds 60"
    $terminal = Start-Program 'pwsh' @('-NoProfile', '-Command', "`"$command`"")
    $job = [Seam.Job]::new()
    $job.Add($terminal.Handle)
    $null = New-Item -ItemType File -Path $marker
    Wait-Until 'app started from a terminal' { (Get-App $desktop).state -eq 'running' } -Seconds 20
    $before = Get-App $desktop
    $job.EndAll()
    $terminal.WaitForExit()
    Start-Sleep -Milliseconds 500
    Assert-Equal $before.pid (Get-App $desktop).pid 'app after everything that belonged to the terminal ended'
    Assert-Equal 0 (Get-Process -Id $before.pid).MainWindowHandle 'window of the app'
    Assert-Equal 'Seam is already running' (& $seam start --instance $desktop) 'answer to starting it twice'

    $failed = (& $seam start --instance $laptop -- --listen "127.0.0.1:$desktopPort" 2>&1) -join ' '
    Assert-Equal 1 $LASTEXITCODE 'exit code when the port is taken'
    Assert-Equal $true ($failed -match "Seam did not start: .*127\.0\.0\.1:$desktopPort") "reason being given: $failed"
    Assert-Equal $true ((& $seam status --instance $laptop)[0] -match "not running. The last start failed: .*127\.0\.0\.1:$desktopPort") 'reason in the status'
    $failed = (& $seam start --instance $laptop -- --bogus 2>&1) -join ' '
    Assert-Equal $true ($failed -match "Seam did not start: .*'--bogus'") "wrong option being named: $failed"

    Assert-Equal 'by hand, with: seam start' (Get-Line 'Start') 'how a copy starts'
    Assert-Equal $null (Get-AtSignIn) 'copy registered to start at sign-in by itself'
    Set-Content -LiteralPath $config -Value "[app]`nstart_at_sign_in = true"
    Wait-Until 'copy registered after the person chose it' { (Get-AtSignIn) -eq "`"$app`" --at-sign-in --instance $desktop `"--name`" `"$desktop`" `"--listen`" `"127.0.0.1:$desktopPort`" `"--tray-icon`"" } -Seconds 5
    Assert-Equal 'at sign-in' (Get-Line 'Start') 'how the copy starts now'
    Set-Content -LiteralPath $config -Value "[app]`nstart_at_sign_in = false"
    Wait-Until 'copy not registered any more' { $null -eq (Get-AtSignIn) } -Seconds 5
    $unwanted = Start-Program $app @('--at-sign-in', '--instance', $laptop, '--listen', '127.0.0.1:0')
    Assert-Equal $true $unwanted.WaitForExit(5000) 'copy ending when Windows starts it although the person turned that off'

    Wait-Until 'icon in the tray' { [Seam.Display]::HasTrayIcon($name) }
    & $seam start --instance $laptop -- --name $laptop --listen 127.0.0.1:0
    Assert-Equal $false ([Seam.Display]::HasTrayIcon("Seam ($laptop)")) 'icon of a copy that did not ask for one'
    Connect-Copies $laptop $desktop "127.0.0.1:$desktopPort"

    if ($env:CI) {
        $up, $down, $enter = 0x26, 0x28, 0x0D
        foreach ($expected in 'is on', 'is off') {
            [Seam.Display]::OpenTrayMenu($name)
            Wait-Until 'menu of the tray icon open' { [Seam.Display]::HasOpenMenu() } -Seconds 3
            Start-Sleep -Milliseconds 300
            foreach ($key in $down, $down, $enter) {
                [Seam.Display]::PressInTrayMenu($name, $key)
                Start-Sleep -Milliseconds 100
            }
            Wait-Until "sharing $expected after the menu of the tray icon" { @(& $seam sharing --instance $desktop)[0].EndsWith($expected) } -Seconds 5
        }
        foreach ($expected in 'stopped*', 'may work*') {
            [Seam.Display]::OpenTrayMenu($name)
            Wait-Until 'menu of the tray icon open' { [Seam.Display]::HasOpenMenu() } -Seconds 3
            Start-Sleep -Milliseconds 300
            foreach ($key in $up, $up, $enter) {
                [Seam.Display]::PressInTrayMenu($name, $key)
                Start-Sleep -Milliseconds 100
            }
            Wait-Until "agents $expected after the menu of the tray icon" { (Get-Line 'Agents') -like $expected } -Seconds 5
        }
    }
    else { Write-Output 'skip  the menu of the tray icon, because it would open on the screen of the person' }

    if ($env:CI) {
        [Seam.Display]::OpenTrayMenu($name)
        Wait-Until 'menu open before the end' { [Seam.Display]::HasOpenMenu() } -Seconds 3
    }
    [Seam.Display]::AskToClose($name)
    Wait-Until 'app ended when asked to' { (Get-App $desktop).state -eq 'not_running' } -Seconds 5
    Assert-Equal $false ([Seam.Display]::HasTrayIcon($name)) 'icon after the app ended'
    Wait-Until 'other computer told at once' { (Get-Connections $laptop) -eq "$desktop=False" } -Seconds 2
}
finally {
    foreach ($copy in $copies) {
        $running = Get-App $copy
        if ($running.state -eq 'running') {
            $process = Get-Process -Id $running.pid
            Stop-Process -InputObject $process
            $process.WaitForExit()
        }
    }
    Stop-Started
    if ($null -ne (Get-AtSignIn)) { Remove-ItemProperty -LiteralPath $atSignIn -Name $name }
    if (Test-Path -LiteralPath $marker) { Remove-Item -LiteralPath $marker }
    Remove-AppData $copies
}
exit 0
