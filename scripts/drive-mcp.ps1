#requires -Version 7.0
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

. (Join-Path $PSScriptRoot 'driving.ps1')
. (Join-Path $PSScriptRoot 'display.ps1')
. (Join-Path $PSScriptRoot 'report.ps1')
. (Join-Path $PSScriptRoot 'mcp.ps1')

$desktop = "drive-$PID-desktop"
$laptop = "drive-$PID-laptop"
$copies = @($desktop, $laptop)
$laptopPort = Get-FreePort
$folder = Join-Path ([IO.Path]::GetTempPath()) "seam-drive-$PID"
$report = Join-Path $folder 'window.json'
$client = Join-Path $root 'target/mcp-client'
$onLaptop = @{ computer = $laptop }
$commands = 'check', 'click', 'computers', 'elements', 'press', 'real_click', 'real_press', 'real_scroll', 'real_type', 'screenshot', 'scroll', 'type', 'windows'

function Get-ElementId([string] $Tree, [string] $Name) {
    $row = [regex]::Matches($Tree, "- \[(s[0-9a-f]+:\d+)\] \w+ `"$Name`"")
    if ($row.Count -ne 1) { throw "There are $($row.Count) elements named $Name in: $Tree" }
    $row[0].Groups[1].Value
}

function Assert-Refused($Result, [string] $Pattern, [string] $What) {
    Assert-Equal $true ([bool] $Result.isError -and (Get-Said $Result) -match $Pattern) "$What, with: $(Get-Said $Result)"
}

function Save-Picture($Result, [string] $To) {
    $image = @($Result.content | Where-Object type -EQ 'image')[0]
    [IO.File]::WriteAllBytes($To, [Convert]::FromBase64String($image.data))
    $picture = [Drawing.Bitmap]::new($To)
    try { "$($image.mimeType) $($picture.Width)x$($picture.Height)" } finally { $picture.Dispose() }
}

function Get-PictureNumber($Result) { [int] [regex]::Match((Get-Said $Result), '^Picture (\d+) ').Groups[1].Value }

try {
    $null = New-Item -ItemType Directory -Path $folder
    Install-McpClient $client
    $null = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
    $null = Start-Program $app @('--instance', $laptop, '--name', $laptop, '--listen', "127.0.0.1:$laptopPort")
    Wait-Until 'both apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }
    Connect-Copies $desktop $laptop "127.0.0.1:$laptopPort"

    $nameless = Start-McpClient $client @($seam, 'mcp', '--instance', $desktop)
    Assert-Refused (Invoke-Tool $nameless 'windows' $onLaptop) 'say who you are' 'agent without a name refused'
    Assert-Refused (Invoke-Tool $nameless 'windows' ($onLaptop + @{ agent = 'Claude' })) 'does not let this computer see it' 'agent that gives its name getting further'

    $agent = Start-McpClient $client @($seam, 'mcp', '--instance', $desktop, '--agent', 'Claude')
    $offered = Invoke-McpClient $agent @{}
    Assert-Equal ($commands -join ' ') (($offered.tools.name | Sort-Object) -join ' ') 'tools'
    Assert-Equal $true ($offered.instructions -match 'Only the person decides') 'instructions saying who decides'

    $listed = Get-Said (Invoke-Tool $agent 'computers') | ConvertFrom-Json
    Assert-Equal "$desktop $laptop True" "$($listed.this_computer.name) $($listed.paired[0].name) $($listed.paired[0].connected)" 'computers listed'
    $answer = Get-Said (Invoke-Tool $agent 'check' ($onLaptop + @{ permission = 'see' })) | ConvertFrom-Json
    Assert-Equal $false $answer.allowed 'see being allowed'
    foreach ($tool in 'windows', 'screenshot') {
        $byCommand = (& $seam $tool --on $laptop --agent Claude --instance $desktop 2>&1) -join ' '
        $byTool = Invoke-Tool $agent $tool $onLaptop
        Assert-Refused $byTool 'does not let this computer see it' "$tool refused without see"
        Assert-Equal $byCommand "Error: $(Get-Said $byTool)" "the command and the tool $tool giving the same reason"
    }
    Assert-Refused (Invoke-Tool $agent 'real_press' ($onLaptop + @{ keys = 'f24' })) 'does not let this computer control it' 'real input refused without control'
    Assert-Refused (Invoke-Tool $agent 'windows' @{ computer = 'nobody' }) 'no paired computer is named nobody' 'unknown computer refused'
    Assert-Refused (Invoke-Tool $agent 'press' ($onLaptop + @{ key = 'a' })) 'either an element or a window' 'key without a place refused'
    Assert-Refused (Invoke-Tool $agent 'click' ($onLaptop + @{ element = 'nonsense' })) 'an element is written as' 'wrong element refused'
    Assert-Refused (Invoke-Tool $agent 'click' ($onLaptop + @{ at = @{ picture = 7; x = 1; y = 1 } })) 'there is no picture 7' 'unknown picture refused'
    Assert-Refused (Invoke-Tool $agent 'real_type' ($onLaptop + @{ text = 'a'; window = 5 })) 'nothing was done, because real_type has no argument window' 'argument that the tool does not have refused'
    Assert-Refused (Invoke-Tool $agent 'windows' ($onLaptop + @{ agent = 'Other' })) 'has no argument agent' 'another name than the one of the server refused'
    Assert-Refused (Invoke-Tool $agent 'real_press' ($onLaptop + @{ keys = 'f24'; wait = 300 })) 'wait is at most 60 seconds' 'too long a wait refused'
    Assert-Refused (Invoke-Tool $nameless 'windows' ($onLaptop + @{ agent = 'a/b' })) 'an agent name is 1 to 63 letters' 'wrong name explained'

    if ($isAdministrator -and $env:CI) {
        & (Join-Path $PSScriptRoot 'fetch-cua-driver.ps1') -To (Join-Path $programs 'cua-driver')
        Set-Display 1920 1080 100
        Initialize-Question
        & $service install --instance $laptop
        $null = Invoke-Allow $desktop $laptop @('see', 'control') $true
        $title = "Seam test $PID åäö"
        $null = Start-Program 'pwsh' @('-NoProfile', '-File', "`"$(Join-Path $PSScriptRoot 'test-window.ps1')`"", '-Title', "`"$title`"", '-Report', "`"$report`"", '-Left', '700', '-Top', '500', '-Seconds', '120')
        Wait-Until 'test window open' { Test-Path -LiteralPath $report } -Seconds 20
        [Seam.Display]::UsePhysicalPixels()
        [Seam.Display]::Focus([IntPtr] (Read-Report $report).handle)

        $windows = (Get-Said (Invoke-Tool $agent 'windows' $onLaptop) | ConvertFrom-Json).windows
        $window = $windows | Where-Object title -EQ $title
        $tree = Get-Said (Invoke-Tool $agent 'elements' ($onLaptop + @{ window = $window.id }))
        $typed = Invoke-Tool $agent 'type' ($onLaptop + @{ element = Get-ElementId $tree 'Note'; text = 'Claude says åäö' })
        Assert-Equal 'Done, and seen to work' (Get-Said $typed) 'answer to typing'
        Wait-Until 'text in the window' { (Read-Report $report).text -eq 'Claude says åäö' }
        $null = Invoke-Tool $agent 'click' ($onLaptop + @{ element = Get-ElementId $tree 'Save' })
        Wait-Until 'click on an element' { (Read-Report $report).clicks -eq 1 }

        $whole = Invoke-Tool $agent 'screenshot' $onLaptop
        Assert-Equal 'image/png 1456x819' (Save-Picture $whole (Join-Path $PSScriptRoot '../target/mcp.png')) 'picture for the agent'
        $x, $y = [Seam.Display]::CenterOf([IntPtr] (Read-Report $report).saveHandle).Split(',') | ForEach-Object { [int] $_ }
        $inPicture = @{ picture = Get-PictureNumber $whole; x = [int] [Math]::Floor($x * 1456 / 1920); y = [int] [Math]::Floor($y * 819 / 1080) }
        $null = Invoke-Tool $agent 'click' ($onLaptop + @{ at = $inPicture })
        Wait-Until 'click at a position in the picture' { (Read-Report $report).clicks -eq 2 }

        $around = @{ picture = $inPicture.picture; x = $inPicture.x - 60; y = $inPicture.y - 40; width = 120; height = 80 }
        $part = Invoke-Tool $agent 'screenshot' ($onLaptop + @{ part = $around })
        Assert-Equal $true ((Save-Picture $part (Join-Path $folder 'part.png')) -match '^image/png 15[89]x10[56]$') 'part of the picture having every pixel'
        $null = Invoke-Tool $agent 'click' ($onLaptop + @{ at = @{ picture = Get-PictureNumber $part; x = 79; y = 53 } })
        Wait-Until 'click at a position in the part' { (Read-Report $report).clicks -eq 3 }

        $sent = Invoke-Tool $agent 'real_click' ($onLaptop + @{ at = $inPicture; wait = 20 })
        Assert-Equal 'Sent. Look again to see whether it worked' (Get-Said $sent) 'answer to a real click'
        Wait-Until 'real click at a position in the picture' { (Read-Report $report).clicks -eq 4 }

        [Seam.Display]::TouchMouse(0)
        Assert-Refused (Invoke-Tool $agent 'real_press' ($onLaptop + @{ keys = 'f6' })) 'user is active' 'real input refused while the person is active'
        [Seam.Display]::TouchMouse(0)
        $given = Invoke-McpClient $agent @{ tool = 'real_press'; arguments = $onLaptop + @{ keys = 'f6'; wait = 30 }; cancelAfter = 300 }
        Assert-Equal $true ($null -ne $given.PSObject.Properties['failure']) 'waiting call cancelled by the client'
        Wait-Until 'cancelled call ending on the other computer' {
            $last = & $seam log --last 1 --json --instance $laptop | ConvertFrom-Json
            $last.action -eq 'really press keys' -and $last.result -eq 'given up'
        } -Seconds 3

        $leaving = Start-McpClient $client @($seam, 'mcp', '--instance', $desktop, '--agent', 'Leaver')
        $null = Invoke-Tool $leaving 'computers'
        [Seam.Display]::TouchMouse(0)
        $leaving.StandardInput.WriteLine((@{ tool = 'real_press'; arguments = $onLaptop + @{ keys = 'f6'; wait = 30 } } | ConvertTo-Json -Compress))
        Wait-Until 'call of the leaving client waiting' {
            $last = & $seam log --last 1 --json --instance $laptop | ConvertFrom-Json
            $last.agent -eq 'Leaver' -and $last.result -eq 'started'
        } -Seconds 3
        Stop-Process -InputObject $leaving
        Wait-Until 'call ending with its client' {
            (& $seam log --last 1 --json --instance $laptop | ConvertFrom-Json).result -eq 'given up'
        } -Seconds 3

        Set-Display 1024 768 100
        Assert-Refused (Invoke-Tool $agent 'click' ($onLaptop + @{ at = $inPicture })) 'its monitors changed since that picture' 'picture from before the monitors changed refused'
    }
    else { Write-Output 'skip  seeing and controlling, because only CI may take over the screen' }

    $agent.StandardInput.Close()
    Assert-Equal $true ($agent.WaitForExit(10000)) 'server and client ending together'
}
finally {
    Stop-Started
    Remove-AppData $copies
    if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
    if ($isAdministrator) { & $service uninstall --instance $laptop }
}
exit 0
