#requires -Version 7.0
[CmdletBinding()]
param(
    [ValidateSet('comments', 'features', 'scripts')][string[]] $Step = @('comments', 'features', 'scripts')
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$fixes = @{
    comments = 'Run: pwsh scripts/comments.ps1, then say what each comment said in a name or a test.'
    features = 'Fix the feature file or the driver named above. The verify skill in .agents/skills/verify says what a feature needs.'
    scripts = 'A script in scripts/ no longer does what scripts/test-scripts.ps1 expects. Fix the script, or the test if the change was intended.'
}

Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    foreach ($name in $Step) {
        Write-Output "== $name"
        switch ($name) {
            'comments' { & (Join-Path $PSScriptRoot 'comments.ps1') -VerifyNoChanges }
            'features' { & (Join-Path $PSScriptRoot 'features.ps1') }
            'scripts' { & (Join-Path $PSScriptRoot 'test-scripts.ps1') }
        }
        if ($LASTEXITCODE -ne 0) {
            Write-Output "$name failed. $($fixes[$name])"
            exit $LASTEXITCODE
        }
    }
}
finally {
    Pop-Location
}
