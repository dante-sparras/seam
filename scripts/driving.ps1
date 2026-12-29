#requires -Version 7.0
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$root = Split-Path -Parent $PSScriptRoot
cargo build --quiet --workspace --manifest-path (Join-Path $root 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw 'The build failed.' }
$metadata = cargo metadata --no-deps --format-version 1 --manifest-path (Join-Path $root 'Cargo.toml') | ConvertFrom-Json
$programs = Join-Path $metadata.target_directory 'debug'
$seam = Join-Path $programs 'seam.exe'
$app = Join-Path $programs 'seam-app.exe'
$service = Join-Path $programs 'seam-service.exe'

$started = [Collections.Generic.List[Diagnostics.Process]]::new()

function Assert-Equal($Expected, $Actual, [string] $What) {
    if ($Expected -ne $Actual) { throw "$What is '$Actual', not '$Expected'." }
    Write-Output "ok  $What is '$Actual'"
}

function Start-Program([string] $Path, [string[]] $Arguments) {
    $process = Start-Process -FilePath $Path -ArgumentList $Arguments -PassThru -WindowStyle Hidden
    $started.Add($process)
    $process
}

function Wait-Until([string] $What, [scriptblock] $Condition, [int] $Seconds = 10) {
    $deadline = [DateTime]::UtcNow.AddSeconds($Seconds)
    while ([DateTime]::UtcNow -lt $deadline) {
        if (& $Condition) {
            Write-Output "ok  $What"
            return
        }
        Start-Sleep -Milliseconds 50
    }
    throw "Within $Seconds seconds this did not happen: $What."
}

function Stop-Started {
    foreach ($process in $started) {
        if (-not $process.HasExited) {
            Stop-Process -InputObject $process
            $process.WaitForExit()
        }
    }
}

function Remove-AppData([string[]] $Instances) {
    foreach ($instance in $Instances) {
        $folder = Join-Path $env:LOCALAPPDATA "Seam/$instance"
        if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force }
    }
}

function Get-FreePort {
    $socket = [Net.Sockets.UdpClient]::new([Net.IPEndPoint]::new([Net.IPAddress]::Loopback, 0))
    try { $socket.Client.LocalEndPoint.Port } finally { $socket.Dispose() }
}

function Get-Connections([string] $Copy) {
    $list = & $seam computers --json --instance $Copy | ConvertFrom-Json
    $computers = $list ? @($list.paired) : @()
    ($computers | ForEach-Object { "$($_.name)=$($_.connected)" }) -join ','
}

function Start-Pair([string] $Copy, [string[]] $Arguments) {
    $start = [Diagnostics.ProcessStartInfo]::new($seam)
    foreach ($argument in @('pair', '--instance', $Copy) + $Arguments) { $start.ArgumentList.Add($argument) }
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [Diagnostics.Process]::Start($start)
    $started.Add($process)
    $process
}

function Read-Step([Diagnostics.Process] $Process, [string] $State) {
    while ($true) {
        $line = $Process.StandardOutput.ReadLineAsync()
        if (-not $line.Wait(15000)) { throw "seam pair did not reach '$State' in time." }
        if ($null -eq $line.Result) { throw "seam pair ended before '$State': $($Process.StandardError.ReadToEnd())" }
        $step = $line.Result | ConvertFrom-Json
        if ($step.state -eq $State) { return $step }
        if ($step.state -eq 'failed') { throw "seam pair failed before '$State': $($step.reason)" }
    }
}

function Read-Until([Diagnostics.Process] $Process, [string] $Text) {
    $seen = ''
    $character = [char[]]::new(1)
    while (-not $seen.EndsWith($Text)) {
        $read = $Process.StandardOutput.ReadAsync($character, 0, 1)
        if (-not $read.Wait(15000) -or $read.Result -eq 0) { throw "seam pair did not show '$Text', only '$seen'." }
        $seen += $character[0]
    }
    $seen
}

function Wait-Exit([Diagnostics.Process] $Process) {
    if (-not $Process.WaitForExit(15000)) { throw 'seam pair did not end.' }
    $Process.ExitCode
}

function Connect-Copies([string] $Caller, [string] $Waiter, [string] $WaiterAddress) {
    $waiting = Start-Pair $Waiter @('--json')
    $null = Read-Step $waiting 'waiting'
    $calling = Start-Pair $Caller @($WaiterAddress, '--json')
    foreach ($side in @($calling, $waiting)) {
        $null = Read-Step $side 'compare'
        $side.StandardInput.WriteLine('yes')
    }
    foreach ($side in @($calling, $waiting)) {
        if ((Wait-Exit $side) -ne 0) { throw "$Caller and $Waiter did not pair." }
    }
    Wait-Until "$Caller and $Waiter paired and connected" {
        (Get-Connections $Caller) -eq "$Waiter=True" -and (Get-Connections $Waiter) -eq "$Caller=True"
    }
}

$identity = [Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()
$isAdministrator = $identity.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)

function Initialize-Question {
    Add-Type -Namespace Seam -Name Question -MemberDefinition @'
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowW(string type, string title);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetDlgItemTextW(IntPtr dialog, int item, System.Text.StringBuilder text, int length);
[DllImport("user32.dll")] public static extern bool PostMessageW(IntPtr window, uint message, IntPtr first, IntPtr second);
'@
}

function Invoke-Allow([string] $Computer, [string] $Instance, [string[]] $Permissions, [bool] $SayYes) {
    Invoke-Question (@('allow', $Computer) + $Permissions + @('--instance', $Instance)) $SayYes
}

function Wait-Question([bool] $SayYes, $Asker = $null) {
    $deadline = [DateTime]::UtcNow.AddSeconds(15)
    do {
        if ($Asker -and $Asker.HasExited) { throw "seam ended without a question: $($Asker.StandardError.ReadToEnd())" }
        if ([DateTime]::UtcNow -gt $deadline) { throw 'seam showed no question.' }
        Start-Sleep -Milliseconds 100
        $dialog = [Seam.Question]::FindWindowW('#32770', 'Seam')
    } while ($dialog -eq [IntPtr]::Zero)
    $text = [Text.StringBuilder]::new(2000)
    $null = [Seam.Question]::GetDlgItemTextW($dialog, 0xFFFF, $text, $text.Capacity)
    $yes, $no = 6, 7
    $null = [Seam.Question]::PostMessageW($dialog, 0x0111, [IntPtr]($SayYes ? $yes : $no), [IntPtr]::Zero)
    $text.ToString()
}

function Invoke-Question([string[]] $Arguments, [bool] $SayYes) {
    $start = [Diagnostics.ProcessStartInfo]::new($seam)
    foreach ($argument in $Arguments) { $start.ArgumentList.Add($argument) }
    $start.RedirectStandardOutput = $true
    $start.RedirectStandardError = $true
    $process = [Diagnostics.Process]::Start($start)
    $started.Add($process)

    $question = Wait-Question $SayYes $process
    [pscustomobject]@{
        Question = $question
        Exit = Wait-Exit $process
        Output = $process.StandardOutput.ReadToEnd().Trim()
        Problem = $process.StandardError.ReadToEnd().Trim()
    }
}
