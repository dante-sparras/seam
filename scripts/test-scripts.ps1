#requires -Version 7.0
[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$script:Failures = [Collections.Generic.List[string]]::new()
$script:Count = 0

function Test-Case([string] $Name, [scriptblock] $Body, [object[]] $Arguments = @()) {
    $script:Count++
    try { & $Body @Arguments }
    catch { $script:Failures.Add("${Name}: $($_.Exception.Message)") }
}

function Assert-Equal($Expected, $Actual, [string] $What) {
    if ($Expected -cne $Actual) { throw "$What`n  expected: $Expected`n  actual:   $Actual" }
}

function Assert-Contains([string] $Text, [string] $Part) {
    if (-not $Text.Contains($Part)) { throw "expected the output to contain '$Part'. The output was:`n$Text" }
}

function Invoke-Script([string] $Name, [string[]] $Arguments) {
    $output = & pwsh -NoProfile -File (Join-Path $PSScriptRoot $Name) @Arguments 2>&1
    [pscustomobject]@{ Exit = $LASTEXITCODE; Output = (@($output | ForEach-Object { "$_" }) -join "`n") }
}

function New-Repository([hashtable] $Files) {
    $root = Join-Path ([IO.Path]::GetTempPath()) ('starter-' + [guid]::NewGuid().ToString('N'))
    [void][IO.Directory]::CreateDirectory($root)
    git -C $root init -q
    foreach ($path in $Files.Keys) {
        $full = Join-Path $root $path
        [void][IO.Directory]::CreateDirectory((Split-Path -Parent $full))
        [IO.File]::WriteAllText($full, $Files[$path])
    }
    $root
}

$commented = @(
    @{ Path = 'src/a.py'; Comments = 1; Text = "x = 1  # why`n"; Clean = "x = 1`n" }
    @{ Path = 'run.sh'; Comments = 1; Text = "#!/bin/sh`n# why`necho hi`n"; Clean = "#!/bin/sh`necho hi`n" }
    @{ Path = 'app.ts'; Comments = 2; Text = "// @ts-check`nconst a = 1; // why`n/* block`n   why */`nexport {}`n"; Clean = "// @ts-check`nconst a = 1;`nexport {}`n" }
    @{ Path = 'main.go'; Comments = 1; Text = "//go:build linux`n`npackage main`n`n// why`nfunc main() {}`n"; Clean = "//go:build linux`n`npackage main`n`nfunc main() {}`n" }
    @{ Path = 'lib.rs'; Comments = 1; Text = "fn f<'a>(x: &'a str) {} // why`n"; Clean = "fn f<'a>(x: &'a str) {}`n" }
    @{ Path = 'App.java'; Comments = 1; Text = "class A {`n    /** why */`n    void f() {}`n}`n"; Clean = "class A {`n    void f() {}`n}`n" }
    @{ Path = 'style.css'; Comments = 1; Text = "a { color: red; } /* why */`n"; Clean = "a { color: red; }`n" }
    @{ Path = 'q.sql'; Comments = 1; Text = "SELECT 1; -- why`n"; Clean = "SELECT 1;`n" }
    @{ Path = 'index.html'; Comments = 1; Text = "<p>hi</p>`n<!-- why -->`n"; Clean = "<p>hi</p>`n" }
    @{ Path = 'build.ps1'; Comments = 1; Text = "#requires -Version 7.0`n`$x = 1 # why`n"; Clean = "#requires -Version 7.0`n`$x = 1`n" }
    @{ Path = '.github/workflows/ci.yml'; Comments = 1; Text = "on: push`n# why`njobs: {}`n"; Clean = "on: push`njobs: {}`n" }
    @{ Path = 'config.toml'; Comments = 1; Text = "name = `"a # b`" # why`n"; Clean = "name = `"a # b`"`n" }
    @{ Path = 'Dockerfile'; Comments = 1; Text = "# syntax=docker/dockerfile:1`n# why`nFROM scratch`n"; Clean = "# syntax=docker/dockerfile:1`nFROM scratch`n" }
    @{ Path = '.gitignore'; Comments = 1; Text = "# why`nbin/`n"; Clean = "bin/`n" }
    @{ Path = 'run.bat'; Comments = 1; Text = "@echo off`nREM why`n"; Clean = "@echo off`n" }
)

$clean = @{
    'a.js' = "const u = `"http://example.com`";`nconst t = ``line`n// inside a template string`n``;`n"
    'b.sh' = "echo `"a # b`" `${#arr[@]}`n"
    'c.py' = "s = 'x # y'`n"
    'd.rs' = "fn f<'a>(x: &'a str) -> &'a str { x }`n"
    'e.scss' = "a { background: url(http://x/y.png); }`n"
    'f.ts' = "/// <reference types=`"node`" />`n"
    'g.c' = "#include <stdio.h>`n"
    'h.md' = "<!-- prose is not code -->`n"
}

Test-Case 'comments: names every comment in every kind of file' {
    $files = @{}
    $commented | ForEach-Object { $files[$_.Path] = $_.Text }
    $result = Invoke-Script 'comments.ps1' @('-VerifyNoChanges', '-Root', (New-Repository $files))
    Assert-Equal 1 $result.Exit 'exit code'
    foreach ($case in $commented) { Assert-Contains $result.Output "$($case.Path):" }
    Assert-Contains $result.Output "$(($commented | ForEach-Object { $_.Comments } | Measure-Object -Sum).Sum) comments."
}

Test-Case 'comments: removing them leaves the code and the directives' {
    $files = @{}
    $commented | ForEach-Object { $files[$_.Path] = $_.Text }
    $root = New-Repository $files
    Assert-Equal 0 (Invoke-Script 'comments.ps1' @('-Root', $root)).Exit 'exit code of the removal'
    $after = Invoke-Script 'comments.ps1' @('-VerifyNoChanges', '-Root', $root)
    Assert-Equal 0 $after.Exit "exit code after the removal, with output: $($after.Output)"
    foreach ($case in $commented) {
        Assert-Equal $case.Clean ([IO.File]::ReadAllText((Join-Path $root $case.Path))) $case.Path
    }
}

Test-Case 'comments: strings, URLs, directives and prose are not comments' {
    $result = Invoke-Script 'comments.ps1' @('-VerifyNoChanges', '-Root', (New-Repository $clean))
    Assert-Equal 0 $result.Exit "exit code, with output: $($result.Output)"
}

$accepted = @(
    ,@('feat: add the theme key', 'feat/theme-key')
    ,@('fix(config)!: reject unknown keys', 'bugfix/unknown-keys')
    ,@('chore(deps): Bump actions/checkout from 4 to 5', 'dependabot/github_actions/actions/checkout-5')
    ,@('build: cut 1.2.0', 'release/v1.2.0')
)
foreach ($pair in $accepted) {
    Test-Case "conventional: accepts '$($pair[0])' on $($pair[1])" {
        param($Title, $Branch)
        $result = Invoke-Script 'conventional.ps1' @('-Title', $Title, '-Branch', $Branch)
        Assert-Equal 0 $result.Exit "exit code, with output: $($result.Output)"
    } $pair
}

$rejected = @(
    ,@('Add the theme key', 'feat/theme-key', 'is not a Conventional Commit')
    ,@('feat:add the theme key', 'feat/theme-key', 'is not a Conventional Commit')
    ,@('Feat: add the theme key', 'feat/theme-key', 'is not a Conventional Commit')
    ,@('feat: add the theme key', 'theme-key', 'is not a Conventional Branch')
    ,@('feat: add the theme key', 'feat/Theme_Key', 'is not a Conventional Branch')
    ,@('feat: add the theme key', 'feat/theme--key', 'is not a Conventional Branch')
    ,@('feat: add the theme key', 'feature/v1.2', 'is not a Conventional Branch')
)
foreach ($case in $rejected) {
    Test-Case "conventional: rejects '$($case[0])' on $($case[1])" {
        param($Title, $Branch, $Problem)
        $result = Invoke-Script 'conventional.ps1' @('-Title', $Title, '-Branch', $Branch)
        Assert-Equal 1 $result.Exit 'exit code'
        Assert-Contains $result.Output $Problem
    } $case
}

$frontmatter = "---`nname: verify`ndescription: Drive the app.`n---`n"

function New-SkillRepository([hashtable] $Features, [string] $Pointer = $frontmatter) {
    $files = @{
        '.agents/skills/verify/SKILL.md' = "$frontmatter`n# Verify`n"
        '.claude/skills/verify/SKILL.md' = "$Pointer`n# Verify`n"
        'a.txt' = "a`n"
    }
    $index = "# Features`n"
    foreach ($id in $Features.Keys) {
        $files[".agents/skills/verify/features/$id.md"] = $Features[$id]
        $index += "- [$id]($id.md)`n"
    }
    $files['.agents/skills/verify/features/README.md'] = $index
    New-Repository $files
}

function Get-FeatureText([string] $Id, [string] $Driver) {
    "# $Id`n`nWhat it does.`n`n- Code: [a.txt](../../../../a.txt)`n- Driver: ``$Driver```n`n## Sub-features`n`n## How to get to it (user POV)`n`n## Driving it with pwsh`n`n## Gotchas`n"
}

Test-Case 'features: an empty map passes' {
    $result = Invoke-Script 'features.ps1' @('-Root', (New-SkillRepository @{}))
    Assert-Equal 0 $result.Exit "exit code, with output: $($result.Output)"
    Assert-Contains $result.Output 'no features yet'
}

Test-Case 'features: runs every driver and fails on the one that fails' {
    $root = New-SkillRepository @{ works = (Get-FeatureText 'works' 'exit 0'); breaks = (Get-FeatureText 'breaks' "Write-Output 'saw the wrong title'; exit 3") }
    $result = Invoke-Script 'features.ps1' @('-Root', $root)
    Assert-Equal 1 $result.Exit 'exit code'
    Assert-Contains $result.Output 'PASS works'
    Assert-Contains $result.Output 'FAIL breaks  exit 3'
    Assert-Contains $result.Output 'saw the wrong title'
    Assert-Equal 0 (Invoke-Script 'features.ps1' @('-Root', $root, '-Feature', 'works')).Exit 'exit code for -Feature works'
}

Test-Case 'features: a feature without its driver, code link and sections fails' {
    $result = Invoke-Script 'features.ps1' @('-Root', (New-SkillRepository @{ bare = "# bare`n`n## Gotchas`n" }))
    Assert-Equal 1 $result.Exit 'exit code'
    Assert-Contains $result.Output "bare.md needs a '- Driver:"
    Assert-Contains $result.Output "bare.md needs a '- Code:"
    Assert-Contains $result.Output 'bare.md has the sections [Gotchas]'
}

Test-Case 'features: the Claude Code pointer must match the skill' {
    $result = Invoke-Script 'features.ps1' @('-Root', (New-SkillRepository @{} "---`nname: verify`ndescription: Old.`n---`n"))
    Assert-Equal 1 $result.Exit 'exit code'
    Assert-Contains $result.Output '.claude/skills/verify/SKILL.md is how Claude Code finds the skill'
}

if ($script:Failures.Count -gt 0) {
    $script:Failures | ForEach-Object { Write-Output "FAIL $_" }
    Write-Output "$($script:Failures.Count) of $script:Count script tests failed."
    exit 1
}
Write-Output "$script:Count script tests passed."
exit 0
