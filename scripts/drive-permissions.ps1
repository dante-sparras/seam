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

function Initialize-Question {
    Add-Type -Namespace Seam -Name Question -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string type, string title);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetDlgItemTextW(IntPtr dialog, int item, System.Text.StringBuilder text, int length);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr first, IntPtr second);
'@
}

function Invoke-Allow([string[]] $Permissions, [bool] $SayYes) {
    $start = [Diagnostics.ProcessStartInfo]::new($seam)
    foreach ($argument in @('allow', $desktop) + $Permissions + @('--instance', $laptop)) { $start.ArgumentList.Add($argument) }
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [Diagnostics.Process]::Start($start)
    $started.Add($process)

    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        if ($process.HasExited) { throw "seam allow ended without a question: $($process.StandardError.ReadToEnd())" }
        if ([DateTime]::UtcNow -gt $deadline) { throw 'seam allow showed no question.' }
        Start-Sleep -Milliseconds 100
        $dialog = [Seam.Question]::FindWindowW('#32770', 'Seam')
    } while ($dialog -eq [IntPtr]::Zero)
    $text = [Text.StringBuilder]::new(2000)
    $null = [Seam.Question]::GetDlgItemTextW($dialog, 0xFFFF, $text, $text.Capacity)
    $yes, $no = 6, 7
    $null = [Seam.Question]::PostMessageW($dialog, 0x0111, [IntPtr]($SayYes ? $yes : $no), [IntPtr]::Zero)
    [pscustomobject]@{
        Question = $text.ToString()
        Exit = Wait-Exit $process
        Output = $process.StandardOutput.ReadToEnd().Trim()
        Problem = $process.StandardError.ReadToEnd().Trim()
    }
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
        Initialize-Question
        $output = (& $seam allow $desktop see --instance $laptop 2>&1) -join ' '
        Assert-Equal $true ($output -match "once Seam's service is installed") 'reason to refuse before the service is installed'
        & $service install --instance $laptop
        Assert-Equal 0 $LASTEXITCODE 'exit code of installing the service'

        $answer = Invoke-Allow @('see') $false
        Assert-Equal 1 $answer.Exit 'exit code after saying no to the question'
        Assert-Equal '' (Get-Allowed) 'what the desktop may do after a no'

        $answer = Invoke-Allow @('see') $true
        $key = (@(& $seam status --instance $desktop) -match '^Key:')[0] -replace '^Key:\s+', ''
        Assert-Equal $true ($answer.Question.Contains("called $desktop,")) 'question naming the computer'
        Assert-Equal $true ($answer.Question.Contains("Its key starts with $key.")) 'question showing the key that the desktop shows'
        Assert-Equal $true ($answer.Question.Contains('See the screen') -and -not $answer.Question.Contains('mouse')) 'question naming only what was asked'
        Assert-Equal 0 $answer.Exit "exit code after a yes, with problem '$($answer.Problem)'"
        Assert-Equal $true ($answer.Output.EndsWith("$desktop may now see")) 'answer to allow'
        Assert-Equal 'see' (Get-Allowed) 'what the desktop may do after allowing see'
        $answer = Invoke-Allow @('control', 'secure-desktop') $true
        Assert-Equal 'see,control,secure-desktop' (Get-Allowed) 'what the desktop may do after allowing everything'

        Stop-Process -InputObject $laptopApp
        $laptopApp.WaitForExit()
        $null = Start-Laptop
        Wait-Until 'both connected after a restart' { (Get-Connections $laptop) -eq "$desktop=True" -and (Get-Connections $desktop) -eq "$laptop=True" }
        Assert-Equal 'see,control,secure-desktop' (Get-Allowed) 'what the desktop may do after a restart'

        $left = & $seam deny $desktop control secure-desktop --json --instance $laptop | ConvertFrom-Json
        Assert-Equal 'see' ($left.may -join ',') 'permissions left after denying two'
        Assert-Equal 'see' (Get-Allowed) 'what the desktop may do after denying two'
        $null = & $seam deny $desktop see --instance $laptop
        Assert-Equal '' (Get-Allowed) 'what the desktop may do after denying everything'

        $null = Invoke-Allow @('see') $true
        & $service uninstall --instance $laptop
        Assert-Equal '' (Get-Allowed) 'what the desktop may do after uninstalling the service'
        Write-Output 'skip  a normal user being refused, because this is an administrator'
    }
    else {
        $desktopId = (& $seam computers --json --instance $laptop | ConvertFrom-Json)[0].id
        $output = (& $service allow --instance $laptop --computer $desktopId --name $desktop see 2>&1) -join ' '
        Assert-Equal 1 $LASTEXITCODE 'exit code of a change by a normal user'
        Assert-Equal $true ($output -match 'Run this as an administrator') 'reason a normal user is given'
        $wrote = try { $null = New-Item -Path "HKLM:\SOFTWARE\Seam\$laptop\Permissions" -Force -ErrorAction Stop; $true } catch { $false }
        Assert-Equal $false $wrote 'normal user writing where permissions are stored'
        $output = (& $seam allow $desktop see --instance $laptop 2>&1) -join ' '
        Assert-Equal $true ($output -match "once Seam's service is installed") 'reason to refuse before the service is installed'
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
