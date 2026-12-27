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
$agentBefore = $env:SEAM_AGENT
$env:SEAM_AGENT = 'Claude'
$laptopPort = Get-FreePort
$folder = Join-Path ([IO.Path]::GetTempPath()) "seam-drive-$PID"
$picture = Join-Path $folder 'laptop.png'

function Assert-MatchesScreen([string] $When) {
    $window = Show-Square 301 203 240 120
    try {
        $saved = & $seam screenshot --on $laptop --to $picture --json --instance $desktop | ConvertFrom-Json
        Assert-Equal 0 $LASTEXITCODE "exit code of a screenshot $When"
        $size = Get-PrimaryMonitorSize
        Assert-Equal $size "$($saved.monitor.width)x$($saved.monitor.height)" "size in the answer $When"
        $image = [Drawing.Bitmap]::new($picture)
        try {
            Assert-Equal $size "$($image.Width)x$($image.Height)" "size of the picture $When"
            $isSquare = { param($X, $Y) $image.GetPixel($X, $Y).ToArgb() -eq $window.BackColor.ToArgb() }
            Assert-Equal $true ((& $isSquare 301 203) -and (& $isSquare 540 322)) "corners of the window at their own positions $When"
            Assert-Equal $false ((& $isSquare 300 203) -or (& $isSquare 301 202) -or (& $isSquare 541 322) -or (& $isSquare 540 323)) "window reaching past its corners $When"
        }
        finally { $image.Dispose() }
        Assert-Equal $true (Test-PointHits $window 540 322) "a click at that position reaching the window $When"
    }
    finally { $window.Dispose() }
}

try {
    $null = New-Item -ItemType Directory -Path $folder
    $null = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
    $null = Start-Program $app @('--instance', $laptop, '--name', $laptop, '--listen', "127.0.0.1:$laptopPort")
    Wait-Until 'both apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }
    Connect-Copies $desktop $laptop "127.0.0.1:$laptopPort"

    $refusal = (& $seam screenshot --on $laptop --to $picture --instance $desktop 2>&1) -join ' '
    Assert-Equal 1 $LASTEXITCODE 'exit code without the see permission'
    Assert-Equal $true ($refusal -match "does not let this computer see it.*seam allow `"$desktop`" see") 'refusal saying what to run'
    Assert-Equal $false (Test-Path -LiteralPath $picture) 'picture saved without the see permission'

    if ($isAdministrator) {
        Initialize-Question
        & $service install --instance $laptop
        $null = Invoke-Allow $desktop $laptop @('control') $true
        $null = & $seam screenshot --on $laptop --to $picture --instance $desktop 2>&1
        Assert-Equal 1 $LASTEXITCODE 'exit code with only the control permission'
        $null = Invoke-Allow $desktop $laptop @('see') $true

        if ($env:CI) { Set-Display 1920 1080 100 }
        Assert-MatchesScreen 'at its first scaling'
        $line = & $seam screenshot --on $laptop --to $picture --instance $desktop
        Assert-Equal "Saved monitor 1 of 1 on $laptop, $(Get-PrimaryMonitorSize) pixels, to $picture" $line 'line for a person'
        Push-Location $folder
        try { $null = & $seam screenshot --on $laptop --instance $desktop } finally { Pop-Location }
        Assert-Equal $true (Test-Path -LiteralPath (Join-Path $folder "$laptop-monitor-1.png")) 'picture saved under its own name'
        $missing = (& $seam screenshot --on $laptop --monitor 9 --to $picture --instance $desktop 2>&1) -join ' '
        Assert-Equal 1 $LASTEXITCODE 'exit code for a monitor that is not there'
        Assert-Equal $true ($missing -match 'there is no monitor 9, only 1 to 1') 'missing monitor being named'

        if ($env:CI) {
            Set-Display 1920 1080 150
            Assert-MatchesScreen 'at 150%'
        }
        else { Write-Output 'skip  a scaled monitor, because only CI may change the display' }
    }
    else { Write-Output 'skip  taking a picture, because allowing it needs an administrator' }
}
finally {
    $env:SEAM_AGENT = $agentBefore
    Stop-Started
    Remove-AppData $copies
    if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
    if ($isAdministrator) { & $service uninstall --instance $laptop }
}
exit 0
