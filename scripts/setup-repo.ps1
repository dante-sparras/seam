#requires -Version 7.0
[CmdletBinding()]
param(
    [string] $Repo
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

if (-not $Repo) {
    $Repo = gh repo view --json nameWithOwner --jq .nameWithOwner
    if ($LASTEXITCODE -ne 0) { throw 'Run this inside a clone of the repository, or pass -Repo owner/name.' }
}

$settings = @{
    allow_squash_merge = $true
    allow_merge_commit = $false
    allow_rebase_merge = $false
    allow_auto_merge = $true
    allow_update_branch = $true
    delete_branch_on_merge = $true
    squash_merge_commit_title = 'PR_TITLE'
    squash_merge_commit_message = 'PR_BODY'
}
$applied = $settings | ConvertTo-Json | gh api -X PATCH "repos/$Repo" --input - | ConvertFrom-Json
if ($LASTEXITCODE -ne 0) { throw "Could not change the settings of $Repo." }

$problems = @()
foreach ($name in $settings.Keys | Sort-Object) {
    if ($applied.$name -ne $settings[$name]) {
        $problems += "$name is $($applied.$name), not $($settings[$name])."
    }
}

function Invoke-GitHub([string[]] $Arguments, [string] $Body) {
    $answer = if ($Body) { $Body | gh api @Arguments --input - 2>$null } else { gh api @Arguments 2>$null }
    $refused = $LASTEXITCODE -ne 0
    $parsed = if ($answer) { $answer | ConvertFrom-Json } else { $null }
    [pscustomobject]@{
        Refused = $refused
        Body = $parsed
        Message = if ($refused -and $parsed -and $parsed.PSObject.Properties.Name -contains 'message') { $parsed.message } else { "gh api $($Arguments -join ' ') failed." }
    }
}

$listed = Invoke-GitHub @("repos/$Repo/rulesets")
if ($listed.Refused) {
    $problems += "GitHub refused the rulesets: $($listed.Message)"
}
else {
    $ruleset = Get-Content -LiteralPath (Join-Path (Split-Path -Parent $PSScriptRoot) '.github/rulesets/main.json') -Raw
    $existing = @($listed.Body | Where-Object name -EQ 'main')
    $saved = if ($existing) {
        Invoke-GitHub @('-X', 'PUT', "repos/$Repo/rulesets/$($existing[0].id)") $ruleset
    }
    else {
        Invoke-GitHub @('-X', 'POST', "repos/$Repo/rulesets") $ruleset
    }
    if ($saved.Refused) { $problems += "GitHub refused the ruleset main: $($saved.Message)" }
}

if ($problems) {
    $problems | ForEach-Object { Write-Output $_ }
    Write-Output "GitHub keeps auto-merge and rulesets for public repositories and for private ones on a paid plan. Make $Repo public or move the owner to GitHub Team, then run this again."
    exit 1
}
Write-Output "$Repo merges by squash with the pull request title, may auto-merge, and protects main with the ruleset main, which needs the ci check."
