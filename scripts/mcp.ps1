#requires -Version 7.0
function Install-McpClient([string] $To) {
    $source = Join-Path $PSScriptRoot 'mcp-client'
    $wanted = (Get-FileHash -LiteralPath (Join-Path $source 'package-lock.json')).Hash
    $marker = Join-Path $To 'installed.txt'
    $isInstalled = (Test-Path -LiteralPath $marker) -and (Get-Content -LiteralPath $marker -Raw).Trim() -eq $wanted
    $null = New-Item -ItemType Directory -Path $To -Force
    Copy-Item -Path (Join-Path $source '*') -Destination $To -Force
    if ($isInstalled) { return }
    npm ci --prefix $To --ignore-scripts --no-audit --no-fund --loglevel error
    if ($LASTEXITCODE -ne 0) { throw 'npm could not install the MCP client.' }
    Set-Content -LiteralPath $marker -Value $wanted
}

function Start-McpClient([string] $Client, [string[]] $Server) {
    $start = [Diagnostics.ProcessStartInfo]::new('node')
    foreach ($argument in @((Join-Path $Client 'client.mjs')) + $Server) { $start.ArgumentList.Add($argument) }
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    $process = [Diagnostics.Process]::Start($start)
    $started.Add($process)
    $process
}

function Invoke-McpClient([Diagnostics.Process] $Client, [hashtable] $Request) {
    $Client.StandardInput.WriteLine(($Request | ConvertTo-Json -Compress -Depth 5))
    $line = $Client.StandardOutput.ReadLineAsync()
    if (-not $line.Wait(30000)) { throw "The MCP client did not answer to: $($Request.tool)" }
    if ($null -eq $line.Result) { throw "The MCP client ended before it answered to: $($Request.tool)" }
    $line.Result | ConvertFrom-Json
}

function Invoke-Tool([Diagnostics.Process] $Client, [string] $Tool, [hashtable] $Arguments = @{}) {
    Invoke-McpClient $Client @{ tool = $Tool; arguments = $Arguments }
}

function Get-Said($Result) { @($Result.content | Where-Object type -EQ 'text').text -join "`n" }
