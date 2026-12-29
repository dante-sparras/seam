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

function Start-AsNormalUser([string] $Copy, [int] $Port) {
    $process = [Seam.Display]::StartAsNormalUser($app, "--instance $Copy --name $Copy --listen 127.0.0.1:$Port")
    $started.Add((Get-Process -Id $process))
    Wait-Until "$Copy running as a normal user" { (& $seam status --json --instance $Copy | ConvertFrom-Json).app.state -eq 'running' }
}

function Test-Reach([string] $Copy) { (& $seam sharing --json --instance $Copy | ConvertFrom-Json).reaches_administrator_programs }

function Send-ToLaptop {
    Move-Mouse 1700 540
    Move-Mouse 1919 540
    Wait-Until 'shared pointer on the laptop' { (Get-PointerComputer $desktop) -eq $laptop } -Seconds 3
}

function Send-ToDesktop {
    Move-Mouse 300 540
    Move-Mouse 0 540
    Wait-Until 'shared pointer on the desktop' { (Get-PointerComputer $desktop) -eq $desktop } -Seconds 3
    Start-Sleep -Milliseconds 300
}

function Copy-Text([string] $Text) {
    Set-Clipboard -Value $Text
    [Seam.Display]::GetClipboardSequenceNumber()
}

function Wait-ForCopy([uint] $Sequence, [string] $What) {
    Wait-Until $What { [Seam.Display]::GetClipboardSequenceNumber() -ne $Sequence } -Seconds 5
    Start-Sleep -Milliseconds 300
}

try {
    $null = New-Item -ItemType Directory -Path $folder
    $desktopFolder = Join-Path $env:LOCALAPPDATA "Seam/$desktop"
    $null = New-Item -ItemType Directory -Path $desktopFolder
    Set-Content -LiteralPath (Join-Path $desktopFolder 'config.toml') -Value "[agents]`nstop_hotkey = `"ctrl+alt+shift+f12`""
    $desktopApp = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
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
        Wait-Until 'sharing on everywhere' { @(& $seam sharing --instance $desktop)[0] -eq 'Sharing the mouse and keyboard is on' } -Seconds 5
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
        Start-Sleep -Milliseconds 400
        Assert-Equal 1 (Read-Report $report).clicks "clicks on the other side at $saveX,$saveY with the pointer at $([Seam.Display]::PointerPlace())"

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

        $sequence = Copy-Text "from the desktop $PID"
        Send-ToLaptop
        Wait-ForCopy $sequence 'text arriving on the laptop'
        Assert-Equal "from the desktop $PID" (Get-Clipboard -Raw) 'text on the laptop'
        $sequence = Copy-Text "from the laptop $PID"
        Send-ToDesktop
        Wait-ForCopy $sequence 'text coming home'
        Assert-Equal "from the laptop $PID" (Get-Clipboard -Raw) 'text on the desktop'

        $picture = [Drawing.Bitmap]::new(3, 2)
        $picture.SetPixel(2, 1, [Drawing.Color]::FromArgb(10, 200, 30))
        [Windows.Forms.Clipboard]::SetImage($picture)
        $sequence = [Seam.Display]::GetClipboardSequenceNumber()
        Send-ToLaptop
        Wait-ForCopy $sequence 'picture arriving on the laptop'
        Assert-Equal $true ([Windows.Forms.Clipboard]::ContainsData('PNG')) 'picture as PNG too'
        $arrived = [Drawing.Bitmap] [Windows.Forms.Clipboard]::GetImage()
        $color = $arrived.GetPixel(2, 1)
        Assert-Equal '3x2 10,200,30' "$($arrived.Width)x$($arrived.Height) $($color.R),$($color.G),$($color.B)" 'picture on the laptop'
        Send-ToDesktop

        $secret = [Windows.Forms.DataObject]::new()
        $secret.SetText('a password')
        $secret.SetData('ExcludeClipboardContentFromMonitorProcessing', [IO.MemoryStream]::new([byte[]] @(0, 0, 0, 0)))
        [Windows.Forms.Clipboard]::SetDataObject($secret, $true)
        $sequence = [Seam.Display]::GetClipboardSequenceNumber()
        Send-ToLaptop
        Start-Sleep -Milliseconds 1500
        Assert-Equal $sequence ([Seam.Display]::GetClipboardSequenceNumber()) 'secret staying where it is'
        Send-ToDesktop

        $null = & $seam crossing clipboard off --instance $desktop
        $sequence = Copy-Text 'for this computer only'
        Send-ToLaptop
        Start-Sleep -Milliseconds 1500
        Assert-Equal $sequence ([Seam.Display]::GetClipboardSequenceNumber()) 'clipboard staying when it is turned off'
        Send-ToDesktop
        $null = & $seam crossing clipboard on --instance $desktop

        $right, $left, $scrollLock = 0x27, 0x25, 0x91
        $null = & $seam crossing hotkey ctrl+alt+right right --instance $desktop
        $null = & $seam crossing hotkey ctrl+alt+left $desktop --instance $desktop
        Start-Sleep -Milliseconds 500
        [Seam.Display]::PressTogether($control, $alt, $right)
        Wait-Until 'hotkey crossing to the right' { (Get-PointerComputer $desktop) -eq $laptop } -Seconds 3
        [Seam.Display]::PressTogether($scrollLock)
        Move-Mouse 300 540
        Move-Mouse 0 540
        Start-Sleep -Milliseconds 300
        Assert-Equal $laptop (Get-PointerComputer $desktop) 'pointer staying on the laptop while it is locked'
        Assert-Equal $true ((& $seam crossing --instance $desktop) -match 'stays where it is now').StartsWith('Lock key') 'lock shown'
        [Seam.Display]::PressTogether($scrollLock)
        [Seam.Display]::PressTogether($control, $alt, $left)
        Wait-Until 'hotkey crossing to a computer by name' { (Get-PointerComputer $desktop) -eq $desktop } -Seconds 3
        Assert-Equal $false ([Seam.Display]::IsHeld($control) -or [Seam.Display]::IsHeld($alt)) 'a key of the hotkey left down'

        $null = & $seam crossing delay 1000 --instance $desktop
        Start-Sleep -Milliseconds 500
        Move-Mouse 1700 540
        Move-Mouse 1919 540
        Start-Sleep -Milliseconds 300
        Move-Mouse 1919 541
        Assert-Equal $desktop (Get-PointerComputer $desktop) 'pointer waiting at the edge'
        Start-Sleep -Milliseconds 900
        Move-Mouse 1919 540
        Wait-Until 'pointer crossing after the delay' { (Get-PointerComputer $desktop) -eq $laptop } -Seconds 3
        $null = & $seam crossing delay 0 --instance $desktop
        Start-Sleep -Milliseconds 500
        [Seam.Display]::PressTogether($control, $alt, $left)
        Wait-Until 'pointer home again' { (Get-PointerComputer $desktop) -eq $desktop } -Seconds 3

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

        Stop-Process -InputObject $desktopApp
        $desktopApp.WaitForExit()
        Start-AsNormalUser $desktop (Get-FreePort)
        Start-AsNormalUser $laptop $laptopPort
        Wait-Until 'both connected as normal users' { (Get-Connections $desktop) -eq "$laptop=True" -and (Get-Connections $laptop) -eq "$desktop=True" } -Seconds 20
        Wait-Until 'service lending its hands to the laptop' { Test-Reach $laptop } -Seconds 8
        Assert-Equal $false (Test-Reach $desktop) 'reach without the service'
        $helper = Get-CimInstance Win32_Process -Filter "Name = 'seam-service.exe'" | Where-Object CommandLine -Match " hands --instance $laptop "
        Assert-Equal 'SYSTEM' (Invoke-CimMethod -InputObject $helper -MethodName GetOwner).User 'account of the helper'
        [Seam.Display]::Focus([IntPtr] (Read-Report $report).handle)
        Start-Sleep -Seconds 4
        Move-Mouse 1700 540
        Move-Mouse 1919 540
        Assert-Equal '1919,540' ([Seam.Display]::PointerPlace()) 'pointer at the edge while an administrator program is in front, without the service'

        & $service install --instance $desktop
        Start-Sleep -Seconds 13
        Assert-Equal $false (Test-Reach $desktop) 'reach of the main computer without an approval there'
        $refused = Invoke-Question @('sharing', 'on', '--administrator-programs', '--instance', $desktop) $false
        Assert-Equal $true ($refused.Exit -ne 0 -and $refused.Question -match 'see what you type in such programs') 'saying no to capturing'
        $approved = Invoke-Question @('sharing', 'on', '--administrator-programs', '--instance', $desktop) $true
        Assert-Equal 0 $approved.Exit 'approving capturing'
        Wait-Until 'service lending its hands to the desktop' { Test-Reach $desktop } -Seconds 15
        Start-Sleep -Seconds 4
        [Seam.Display]::Focus([IntPtr] (Read-Report $report).handle)
        Send-ToLaptop
        $before = Read-Report $report
        Move-Mouse $noteX $noteY
        [Seam.Display]::PressMouse($true)
        [Seam.Display]::PressMouse($false)
        Start-Sleep -Milliseconds 300
        [Seam.Display]::PressTogether(0x4B)
        Wait-Until 'text in an administrator program on the other side' { (Read-Report $report).text.Length -eq $before.text.Length + 1 }
        Move-Mouse 300 540
        Move-Mouse 0 540
        Wait-Until 'shared pointer back from the administrator program' { (Get-PointerComputer $desktop) -eq $desktop } -Seconds 3

        Send-ToLaptop
        [Seam.Display]::HoldKey($shift, $true)
        Start-Sleep -Milliseconds 200
        Stop-Service -Name "Seam-$laptop"
        Wait-Until 'helper gone with its service' { -not (Get-CimInstance Win32_Process -Filter "Name = 'seam-service.exe'" | Where-Object CommandLine -Match " hands --instance $laptop ") } -Seconds 5
        Wait-Until 'laptop going on without the service' { -not (Test-Reach $laptop) } -Seconds 5
        [Seam.Display]::HoldKey($shift, $false)
        Start-Sleep -Milliseconds 300
        Assert-Equal $false ([Seam.Display]::IsHeld($shift)) 'shift left down by the helper'
        Start-Service -Name "Seam-$laptop"
        Wait-Until 'laptop using the service again by itself' { Test-Reach $laptop } -Seconds 20

        $null = & $seam sharing off --instance $desktop
        Wait-Until 'helpers gone when sharing is off' { -not (Get-CimInstance Win32_Process -Filter "Name = 'seam-service.exe'" | Where-Object CommandLine -Match ' hands ') } -Seconds 15
        Assert-Equal 'Sharing the mouse and keyboard is off' (& $seam sharing --instance $desktop) 'sharing after turning it off'
    }
    else { Write-Output 'skip  crossing, because only CI may take over the mouse' }
}
finally {
    Stop-Started
    Remove-AppData $copies
    if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
    if ($isAdministrator) { foreach ($copy in $copies) { & $service uninstall --instance $copy } }
}
exit 0
