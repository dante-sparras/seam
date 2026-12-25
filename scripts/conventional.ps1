#requires -Version 7.0
[CmdletBinding()]
param(
    [Parameter(Mandatory)][AllowEmptyString()][string] $Title,
    [Parameter(Mandatory)][AllowEmptyString()][string] $Branch
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$types = 'feat', 'fix', 'docs', 'style', 'refactor', 'perf', 'test', 'build', 'ci', 'chore', 'revert'
$titlePattern = "^($($types -join '|'))(\([a-z0-9]+(-[a-z0-9]+)*\))?!?: \S"
$branchPatterns = @(
    '^(feature|feat|bugfix|fix|hotfix|chore)/[a-z0-9]+(-[a-z0-9]+)*$'
    '^release/v?[a-z0-9]+([.-][a-z0-9]+)*$'
    '^dependabot/'
)

$problems = @()
if ($Title -cnotmatch $titlePattern) {
    $problems += "The title '$Title' is not a Conventional Commit, and the squash merge makes it the commit on main. Write '<type>[(scope)][!]: <description>' with a type from $($types -join ', '), for example 'feat(config): read the theme key'. Fix it with: gh pr edit --title '<new title>'"
}
if (-not @($branchPatterns | Where-Object { $Branch -cmatch $_ })) {
    $problems += "The branch '$Branch' is not a Conventional Branch. Name it <type>/<description> with a type from feature, feat, bugfix, fix, hotfix, chore or release, in lowercase letters, digits and single hyphens, for example 'feat/theme-key'. A release branch may use dots, for example 'release/v1.2.0'. Rename it with: gh api -X POST repos/{owner}/{repo}/branches/$Branch/rename -f new_name=<type>/<description>"
}
$problems | ForEach-Object { Write-Output $_ }
exit ([int] ($problems.Count -gt 0))
