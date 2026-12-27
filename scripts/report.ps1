#requires -Version 7.0
function Invoke-Patiently([scriptblock] $Action) {
    $deadline = [DateTime]::UtcNow.AddSeconds(5)
    while ($true) {
        try { return & $Action }
        catch [IO.IOException], [UnauthorizedAccessException] {
            if ([DateTime]::UtcNow -gt $deadline) { throw }
            Start-Sleep -Milliseconds 5
        }
    }
}

function Write-Report([string] $Path, [hashtable] $State) {
    $unfinished = "$Path.unfinished"
    $allowsHalfCharacters = [Text.UTF8Encoding]::new($false, $false)
    [IO.File]::WriteAllText($unfinished, ($State | ConvertTo-Json -Compress), $allowsHalfCharacters)
    Invoke-Patiently { [IO.File]::Move($unfinished, $Path, $true) }
}

function Read-Report([string] $Path) {
    Invoke-Patiently { [IO.File]::ReadAllText($Path) } | ConvertFrom-Json
}
