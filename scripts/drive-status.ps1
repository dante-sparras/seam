#requires -Version 7.0
[CmdletBinding()]
param(
    [switch] $InstalledService
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

. (Join-Path $PSScriptRoot 'driving.ps1')

$copies = @('one', 'two') | ForEach-Object { "drive-$PID-$_" }
$installed = [Collections.Generic.List[string]]::new()

function Get-Status([string] $Instance) {
    $output = & $seam status --json --instance $Instance
    if ($LASTEXITCODE -ne 0) { throw "seam status for $Instance ended with exit code $LASTEXITCODE." }
    $output | ConvertFrom-Json
}

try {
    $before = Get-Status $copies[0]
    Assert-Equal 'not_running' $before.app.state 'app before it starts'
    Assert-Equal 'not_running' $before.service.state 'service before it starts'

    $apps = @{}
    foreach ($copy in $copies) {
        $apps[$copy] = Start-Program $app @('--instance', $copy, '--listen', '127.0.0.1:0')
        if ($InstalledService) {
            $installed.Add($copy)
            & $service install --instance $copy
            if ($LASTEXITCODE -ne 0) { throw "Installing the service of $copy ended with exit code $LASTEXITCODE." }
        }
        else {
            $null = Start-Program $service @('console', '--instance', $copy)
        }
    }

    $servicePids = [Collections.Generic.HashSet[int]]::new()
    foreach ($copy in $copies) {
        Wait-Until "app and service of $copy running" {
            $now = Get-Status $copy
            $now.app.state -eq 'running' -and $now.service.state -eq 'running'
        }
        $status = Get-Status $copy
        Assert-Equal $copy $status.instance 'instance'
        Assert-Equal $apps[$copy].Id $status.app.pid "app process of $copy"
        Assert-Equal $false $status.app.as_system "app of $copy running as SYSTEM"
        Assert-Equal ([bool] $InstalledService) $status.service.as_system "service of $copy running as SYSTEM"
        $null = $servicePids.Add($status.service.pid)

        $account = $InstalledService ? 'SYSTEM' : 'you'
        $lines = @(& $seam status --instance $copy)
        Assert-Equal "App:     running, version $($status.app.version), process $($status.app.pid), as you" $lines[0] 'first line'
        Assert-Equal "Service: running, version $($status.service.version), process $($status.service.pid), as $account" $lines[1] 'second line'
    }
    Assert-Equal 2 $servicePids.Count 'number of separate services'

    Stop-Process -InputObject $apps[$copies[0]]
    $apps[$copies[0]].WaitForExit()
    Assert-Equal 'not_running' (Get-Status $copies[0]).app.state 'app of the first copy after it stops'
    Assert-Equal 'running' (Get-Status $copies[0]).service.state 'service of the first copy'
    Assert-Equal 'running' (Get-Status $copies[1]).app.state 'app of the second copy'

    if ($InstalledService) {
        & $service install --instance $copies[0] 2>&1 | Out-Null
        Assert-Equal 1 $LASTEXITCODE 'exit code of a second install'
        Assert-Equal 'running' (Get-Status $copies[0]).service.state 'service after a second install'

        foreach ($copy in $copies) {
            & $service uninstall --instance $copy
            if ($LASTEXITCODE -ne 0) { throw "Uninstalling the service of $copy ended with exit code $LASTEXITCODE." }
            $null = $installed.Remove($copy)
            Assert-Equal 'not_running' (Get-Status $copy).service.state "service of $copy after uninstall"
            Assert-Equal $false (Test-Path (Join-Path $env:ProgramFiles "Seam/$copy")) "folder of $copy left behind"
        }

        $copy = $copies[0]
        $installed.Add($copy)
        $squatter = [IO.Pipes.NamedPipeServerStream]::new("seam.$copy.service")
        & $service install --instance $copy
        Assert-Equal 0 $LASTEXITCODE 'exit code of an install while another program has the open name'
        Assert-Equal $true (Get-Status $copy).service.as_system 'service running as SYSTEM despite the other program'
        $squatter.Dispose()
        & $service uninstall --instance $copy

        $blocker = [IO.Pipes.NamedPipeServerStream]::new("ProtectedPrefix\Administrators\seam.$copy.service")
        $output = (& $service install --instance $copy 2>&1) -join ' '
        Assert-Equal 1 $LASTEXITCODE 'exit code of an install that cannot start'
        Assert-Equal $true ($output -match 'already running') "reason in '$output'"
        $blocker.Dispose()
        Assert-Equal $null (Get-Service "Seam-$copy" -ErrorAction SilentlyContinue) 'service left after a failed install'
        Assert-Equal $false (Test-Path (Join-Path $env:ProgramFiles "Seam/$copy")) 'folder left after a failed install'
        $null = $installed.Remove($copy)
    }
}
finally {
    Stop-Started
    Remove-AppData $copies
    foreach ($copy in @($installed)) { & $service uninstall --instance $copy }
}
exit 0
