#requires -Version 7.0
[CmdletBinding()]
param(
    [string[]] $Feature,
    [switch] $List,
    [string] $Root = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$skill = Join-Path $Root '.agents/skills/verify'
$folder = Join-Path $skill 'features'
$sections = @('Sub-features', 'How to get to it (user POV)', 'Driving it with <harness>', 'Gotchas')

function Read-Feature([IO.FileInfo] $File) {
    $lines = @(Get-Content -LiteralPath $File.FullName)
    $field = {
        param([string] $Name)
        $line = $lines | Where-Object { $_.StartsWith("- ${Name}: ", [StringComparison]::Ordinal) } | Select-Object -First 1
        if ($line) { $line.Substring($Name.Length + 4) } else { '' }
    }
    $driver = [regex]::Match((& $field 'Driver'), '^`(.+)`$')
    [pscustomobject]@{
        Id = $File.BaseName
        File = $File.Name
        Code = @([regex]::Matches((& $field 'Code'), '\]\(([^)]+)\)') | ForEach-Object { $_.Groups[1].Value })
        Driver = if ($driver.Success) { $driver.Groups[1].Value } else { '' }
        Sections = @($lines | Where-Object { $_.StartsWith('## ', [StringComparison]::Ordinal) } | ForEach-Object { $_.Substring(3).Trim() })
    }
}

function Get-Frontmatter([string] $Path) {
    $lines = @(Get-Content -LiteralPath $Path)
    $end = [Array]::IndexOf($lines, '---', 1)
    if ($lines.Count -eq 0 -or $lines[0] -ne '---' -or $end -lt 0) { return $null }
    $lines[1..($end - 1)] -join "`n"
}

function Get-MapProblems($Map) {
    $index = Get-Content -LiteralPath (Join-Path $folder 'README.md') -Raw
    foreach ($item in $Map) {
        if (-not $item.Driver) {
            "$($item.File) needs a '- Driver: ``<command>``' line. The command starts the app, does what a user does, and exits with a nonzero code when what the user would see is wrong."
        }
        if ($item.Code.Count -eq 0) {
            "$($item.File) needs a '- Code: [file](../../../../path)' line linking the files that implement it."
        }
        foreach ($link in $item.Code) {
            if (-not (Test-Path -LiteralPath (Join-Path $folder $link))) { "$($item.File) links $link, which does not exist." }
        }
        $shape = ($item.Sections -join "`n") -creplace '(?m)^Driving it with \S.*$', 'Driving it with <harness>'
        if ($shape -cne ($sections -join "`n")) {
            "$($item.File) has the sections [$($item.Sections -join ', ')]. Use exactly [$($sections -join ', ')], in that order."
        }
        if (-not $index.Contains("]($($item.File))")) {
            "Link $($item.File) from .agents/skills/verify/features/README.md."
        }
    }
    $pointer = Join-Path $Root '.claude/skills/verify/SKILL.md'
    if ((Get-Frontmatter (Join-Path $skill 'SKILL.md')) -cne (Get-Frontmatter $pointer)) {
        '.claude/skills/verify/SKILL.md is how Claude Code finds the skill. Copy the frontmatter of .agents/skills/verify/SKILL.md into it, and keep its body pointing there.'
    }
}

$map = @(Get-ChildItem -LiteralPath $folder -Filter '*.md' | Where-Object Name -NE 'README.md' | Sort-Object Name | ForEach-Object { Read-Feature $_ })
$wanted = @($Feature | ForEach-Object { $_ -split ',' } | Where-Object { $_ })
foreach ($id in $wanted) {
    if (-not @($map | Where-Object Id -EQ $id)) { throw "The feature map has no feature $id. The features are: $(($map.Id) -join ', ')." }
}
if ($wanted) { $map = @($map | Where-Object { $wanted -contains $_.Id }) }

if ($List) {
    $map | ForEach-Object { "$($_.Id)  $($_.Driver)" }
    exit 0
}

$problems = @(Get-MapProblems $map)
if ($problems) {
    $problems | ForEach-Object { Write-Output $_ }
    exit 1
}
if ($map.Count -eq 0) {
    Write-Output 'The feature map has no features yet. Add one in .agents/skills/verify/features when the project has something a user can do.'
    exit 0
}

$failed = 0
Push-Location $Root
try {
    foreach ($item in $map) {
        $output = & pwsh -NoProfile -Command $item.Driver 2>&1
        if ($LASTEXITCODE -eq 0) {
            Write-Output "PASS $($item.Id)"
        }
        else {
            $failed++
            Write-Output "FAIL $($item.Id)  exit $LASTEXITCODE from: $($item.Driver)"
            $output | Select-Object -Last 20 | ForEach-Object { Write-Output "  $_" }
        }
    }
}
finally {
    Pop-Location
}
exit ([int] ($failed -gt 0))
