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
$onTheLaptop = Join-Path $env:ProgramFiles "Seam/$laptop"
$permissions = @('see', 'control', 'secure-desktop')
$identity = [Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()
$isAdministrator = $identity.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

function Test-Permission([string] $Permission) {
    $output = & $seam check $laptop $Permission --json --instance $desktop
    $code = $LASTEXITCODE
    $answer = $output | ConvertFrom-Json
    if ($answer.allowed -ne ($code -eq 0)) { throw "seam check says allowed is $($answer.allowed), but ended with exit code $code." }
    $answer.allowed
}

function Get-Allowed {
    ($permissions | Where-Object { Test-Permission $_ }) -join ','
}

function Start-Laptop {
    Start-Program $app @('--instance', $laptop, '--name', $laptop, '--listen', "127.0.0.1:$laptopPort")
}

try {
    $null = Start-Program $app @('--instance', $desktop, '--name', $desktop, '--listen', '127.0.0.1:0')
    $laptopApp = Start-Laptop
    Wait-Until 'both apps running' {
        -not ($copies | Where-Object { (& $seam status --json --instance $_ | ConvertFrom-Json).app.state -ne 'running' })
    }
    Connect-Copies $desktop $laptop "127.0.0.1:$laptopPort"

    Assert-Equal '' (Get-Allowed) 'what the desktop may do after pairing'
    $deeds = @{ 'see' = 'see it'; 'control' = 'control it'; 'secure-desktop' = 'use its login screen and approval prompts' }
    foreach ($permission in $permissions) {
        $refusal = (& $seam check $laptop $permission --instance $desktop 2>&1) -join ' '
        Assert-Equal "$laptop does not let this computer $($deeds[$permission]). To allow it, run this on ${laptop}: seam allow `"$desktop`" $permission" $refusal "refusal of $permission"
    }
    Assert-Equal "${desktop}: connected, may do nothing to this computer" (& $seam computers --instance $laptop) 'list on the laptop'

    $unknown = (& $seam check nobody see --instance $desktop 2>&1) -join ' '
    Assert-Equal 1 $LASTEXITCODE 'exit code for an unknown computer'
    Assert-Equal $true ($unknown -match 'no paired computer is named nobody') 'unknown computer being named'

    if ($isAdministrator) {
        Assert-Equal "$desktop may now see" (& $seam allow $desktop see --instance $laptop | Select-Object -Last 1) 'answer to allow'
        Assert-Equal 'see' (Get-Allowed) 'what the desktop may do after allowing see'
        $list = & $seam allow $desktop control secure-desktop --json --instance $laptop | ConvertFrom-Json
        Assert-Equal 'see,control,secure-desktop' ($list.may -join ',') 'permissions after allowing two more'
        Assert-Equal 'see,control,secure-desktop' (Get-Allowed) 'what the desktop may do after allowing everything'

        Stop-Process -InputObject $laptopApp
        $laptopApp.WaitForExit()
        $null = Start-Laptop
        Wait-Until 'both connected after a restart' { (Get-Connections $laptop) -eq "$desktop=True" -and (Get-Connections $desktop) -eq "$laptop=True" }
        Assert-Equal 'see,control,secure-desktop' (Get-Allowed) 'what the desktop may do after a restart'

        $null = & $seam deny $desktop control secure-desktop --instance $laptop
        Assert-Equal 0 $LASTEXITCODE 'exit code of deny'
        Assert-Equal 'see' (Get-Allowed) 'what the desktop may do after denying two'
        $null = & $seam deny $desktop see --instance $laptop
        Assert-Equal '' (Get-Allowed) 'what the desktop may do after denying everything'
        Write-Output 'skip  a normal user being refused, because this is an administrator'
    }
    else {
        $desktopId = (& $seam computers --json --instance $laptop | ConvertFrom-Json)[0].id
        $output = (& $service permissions --instance $laptop --computer $desktopId --allow see 2>&1) -join ' '
        Assert-Equal 1 $LASTEXITCODE 'exit code of a change by a normal user'
        Assert-Equal $true ($output -match 'Run this as an administrator') 'reason a normal user is given'
        $wrote = try { $null = New-Item -ItemType Directory -Path $onTheLaptop -ErrorAction Stop; $true } catch { $false }
        Assert-Equal $false $wrote 'normal user making the permissions folder'
        Assert-Equal '' (Get-Allowed) 'what the desktop may do after a normal user tried'
        Write-Output 'skip  allowing and denying, because this is not an administrator'
    }
}
finally {
    Stop-Started
    Remove-AppData $copies
    if ($isAdministrator) { & $service uninstall --instance $laptop }
}
exit 0
