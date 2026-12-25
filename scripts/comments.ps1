#requires -Version 7.0
[CmdletBinding()]
param(
    [switch] $VerifyNoChanges,
    [string] $Root = (Split-Path -Parent $PSScriptRoot)
)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest

$directives = @(
    '^#!'
    '^#requires\b'
    '^#\s*-\*-'
    '^#\s*(zizmor|yaml-language-server|shellcheck|noqa|type|pylint|ruff|fmt|mypy|pyright|rubocop|frozen_string_literal|syntax|escape|SPDX-License-Identifier)\b'
    '^//\s*(@ts-|eslint|biome-ignore|prettier-ignore|nolint|swift-tools-version|SPDX-License-Identifier)'
    '^//go:'
    '^// \+build'
    '^///\s*<reference\b'
    '^/\*\s*(eslint|global\b|prettier-ignore|@jsx|webpackChunkName)'
    '^<!--\s*(prettier-ignore|markdownlint)'
    '^\{-#'
)

function New-Syntax([string[]] $Quotes = @(), [string[]] $Line = @(), [string[][]] $Block = @(), [switch] $LineStart, [switch] $IgnoreCase) {
    $parts = @()
    foreach ($quote in $Quotes) {
        $q = [regex]::Escape($quote)
        $newline = if ($quote -eq '`') { '' } else { '\n' }
        $parts += "${q}(?:\\.|[^${q}\\${newline}])*${q}?"
    }
    foreach ($pair in $Block) {
        $parts += "(?<c>$([regex]::Escape($pair[0]))[\s\S]*?(?:$([regex]::Escape($pair[1]))|\z))"
    }
    $before = if ($LineStart) { '(?<=^[ \t]*@?)' } else { '(?<=^|\s)' }
    foreach ($marker in $Line) {
        $parts += "(?<c>$before$([regex]::Escape($marker))[^\r\n]*)"
    }
    $options = [Text.RegularExpressions.RegexOptions]::Multiline
    if ($IgnoreCase) { $options = $options -bor [Text.RegularExpressions.RegexOptions]::IgnoreCase }
    [regex]::new($parts -join '|', $options)
}

$hash = New-Syntax -Quotes '"', "'" -Line '#'
$slash = New-Syntax -Quotes '"', "'", '`' -Line '//' -Block @(, @('/*', '*/'))
$syntaxes = [ordered]@{
    '\.(sh|bash|zsh|fish|py|pyi|rb|pl|pm|r|jl|ex|exs|nim|cr|toml|cmake|mk|conf|tf|tfvars|hcl|nix)$' = $hash
    '(^|/)(Dockerfile|Containerfile|Makefile|GNUmakefile|Justfile|justfile|Gemfile|Rakefile|Procfile|CMakeLists\.txt)$' = $hash
    '\.(c|h|cc|cpp|cxx|hpp|hh|m|mm|cs|java|kt|kts|scala|groovy|gradle|dart|go|js|jsx|mjs|cjs|ts|tsx|mts|cts|swift|php|sol|proto|zig|v|jsonc|json5)$' = $slash
    '\.rs$' = New-Syntax -Quotes '"' -Line '//' -Block @(, @('/*', '*/'))
    '\.fs(i|x)?$' = New-Syntax -Quotes '"' -Line '//' -Block @(, @('(*', '*)'))
    '\.css$' = New-Syntax -Quotes '"', "'" -Block @(, @('/*', '*/'))
    '\.(scss|sass|less)$' = New-Syntax -Quotes '"', "'" -Line '//' -Block @(, @('/*', '*/'))
    '\.sql$' = New-Syntax -Quotes "'", '"' -Line '--' -Block @(, @('/*', '*/'))
    '\.lua$' = New-Syntax -Quotes '"', "'" -Line '--' -Block @(, @('--[[', ']]'))
    '\.(hs|elm|purs)$' = New-Syntax -Quotes '"' -Line '--' -Block @(, @('{-', '-}'))
    '\.(clj|cljs|cljc|edn|el|lisp|scm|rkt)$' = New-Syntax -Quotes '"' -Line ';'
    '\.(html?|xml|xsd|xslt?|svg|xaml|plist|resx|manifest|csproj|fsproj|vbproj|props|targets|slnx)$' = New-Syntax -Block @(, @('<!--', '-->'))
    '\.(bat|cmd)$' = New-Syntax -Line 'rem ', '::' -LineStart -IgnoreCase
    '\.(ini|properties)$|(^|/)\.(editorconfig|gitignore|gitattributes|gitmodules|dockerignore|prettierignore|eslintignore|npmrc)$' = New-Syntax -Line '#', ';' -LineStart
}

function Test-Directive([string] $Comment) {
    foreach ($pattern in $directives) {
        if ($Comment -match $pattern) { return $true }
    }
    $false
}

function Get-SyntaxSpans([string] $Text, [regex] $Syntax) {
    foreach ($match in $Syntax.Matches($Text)) {
        $comment = $match.Groups['c']
        if ($comment.Success -and -not (Test-Directive $comment.Value)) {
            [pscustomobject]@{ Start = $comment.Index; Length = $comment.Length }
        }
    }
}

function Get-PowerShellSpans([string] $Path) {
    $tokens = $null
    $parseErrors = $null
    [void][Management.Automation.Language.Parser]::ParseFile($Path, [ref]$tokens, [ref]$parseErrors)
    if ($parseErrors) { throw "Could not parse ${Path}: $($parseErrors[0])" }
    foreach ($token in $tokens) {
        if ($token.Kind -eq 'Comment' -and -not (Test-Directive $token.Text)) {
            [pscustomobject]@{ Start = $token.Extent.StartOffset; Length = $token.Extent.EndOffset - $token.Extent.StartOffset }
        }
    }
}

function Get-TrailingHash([string] $Line) {
    $quote = $null
    for ($i = 0; $i -lt $Line.Length; $i++) {
        $c = $Line[$i]
        if ($quote) {
            if ($c -eq $quote) { $quote = $null }
        }
        elseif ($c -eq '"' -or $c -eq "'") { $quote = $c }
        elseif ($c -eq '#' -and ($i -eq 0 -or [char]::IsWhiteSpace($Line[$i - 1]))) { return $i }
    }
    -1
}

function Get-YamlSpans([string] $Text) {
    $offset = 0
    $block = $null
    foreach ($line in $Text.Split("`n")) {
        $indent = $line.Length - $line.TrimStart().Length
        if ($block -and $line.Trim().Length -gt 0 -and $indent -le $block.Indent) { $block = $null }
        if (-not $block -or $block.Code) {
            $at = Get-TrailingHash $line
            if ($at -ge 0 -and -not (Test-Directive $line.Substring($at))) {
                [pscustomobject]@{ Start = $offset + $at; Length = $line.TrimEnd("`r").Length - $at }
            }
        }
        if (-not $block -and $line -match '^(\s*)(?:-\s+)?([\w.-]+):\s*[|>][-+0-9]*\s*(?:#.*)?$') {
            $block = @{ Indent = $Matches[1].Length; Code = $Matches[2] -eq 'run' }
        }
        $offset += $line.Length + 1
    }
}

function Get-Spans([string] $Path, [string] $Full) {
    if ($Path -match '\.ps(m|d)?1$') { return Get-PowerShellSpans $Full }
    if ($Path -match '\.ya?ml$') { return Get-YamlSpans ([IO.File]::ReadAllText($Full)) }
    foreach ($pattern in $syntaxes.Keys) {
        if ($Path -match $pattern) { return Get-SyntaxSpans ([IO.File]::ReadAllText($Full)) $syntaxes[$pattern] }
    }
}

function Test-Blank([string] $Line) { $Line.Trim().Length -eq 0 }

function Remove-Spans([string] $Text, [object[]] $Spans) {
    $removed = [bool[]]::new($Text.Length)
    foreach ($span in $Spans) {
        for ($i = $span.Start; $i -lt $span.Start + $span.Length; $i++) { $removed[$i] = $true }
    }
    $lines = [Collections.Generic.List[object]]::new()
    $start = 0
    while ($start -lt $Text.Length) {
        $end = $Text.IndexOf("`n", $start)
        $next = if ($end -lt 0) { $Text.Length } else { $end + 1 }
        $contentEnd = if ($end -lt 0) { $Text.Length } else { $end }
        if ($contentEnd -gt $start -and $Text[$contentEnd - 1] -eq "`r") { $contentEnd-- }
        $kept = [Text.StringBuilder]::new()
        $touched = $false
        for ($i = $start; $i -lt $contentEnd; $i++) {
            if ($removed[$i]) {
                if (-not $touched -or -not $removed[$i - 1]) {
                    $trim = $kept.Length
                    while ($trim -gt 0 -and [char]::IsWhiteSpace($kept[$trim - 1])) { $trim-- }
                    if ($trim -gt 0) { [void]$kept.Remove($trim, $kept.Length - $trim) }
                }
                $touched = $true
            }
            else { [void]$kept.Append($Text[$i]) }
        }
        $content = $kept.ToString()
        $lines.Add([pscustomobject]@{
                Text = if ($touched) { $content.TrimEnd() } else { $content }
                Ending = $Text.Substring($contentEnd, $next - $contentEnd)
                Deleted = $touched -and (Test-Blank $content)
                Group = $touched -and (Test-Blank $content)
            })
        $start = $next
    }
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if (-not $lines[$i].Group -or ($i + 1 -lt $lines.Count -and $lines[$i + 1].Group)) { continue }
        $first = $i
        while ($first -gt 0 -and $lines[$first - 1].Group) { $first-- }
        $prev = $first - 1
        while ($prev -ge 0 -and $lines[$prev].Deleted) { $prev-- }
        $next = $i + 1
        while ($next -lt $lines.Count -and $lines[$next].Deleted) { $next++ }
        $prevLine = if ($prev -ge 0) { $lines[$prev] } else { $null }
        $nextLine = if ($next -lt $lines.Count) { $lines[$next] } else { $null }
        $prevBlank = $prevLine -and (Test-Blank $prevLine.Text)
        $nextBlank = $nextLine -and (Test-Blank $nextLine.Text)
        $opens = $prevLine -and ($prevLine.Text -match '[{(\[]\s*$|^\s*<[^/!?][^>]*[^/]>\s*$')
        $closes = $nextLine -and ($nextLine.Text -match '^\s*([})\]]|</)')
        if ($nextBlank -and ($prevBlank -or -not $prevLine -or $opens)) { $nextLine.Deleted = $true }
        elseif ($prevBlank -and ($closes -or -not $nextLine)) { $prevLine.Deleted = $true }
    }
    -join ($lines | Where-Object { -not $_.Deleted } | ForEach-Object { $_.Text + $_.Ending })
}

Push-Location $Root
try {
    $paths = @(git -c core.quotepath=false ls-files --cached --others --exclude-standard)
    if ($LASTEXITCODE -ne 0) { throw 'Could not list files with Git.' }
    $spans = [ordered]@{}
    foreach ($path in $paths | Sort-Object) {
        $full = Join-Path $Root $path
        if (-not [IO.File]::Exists($full)) { continue }
        $found = @(Get-Spans $path $full)
        if ($found) { $spans[$path] = $found }
    }

    $count = 0
    foreach ($path in $spans.Keys) {
        $full = Join-Path $Root $path
        $text = [IO.File]::ReadAllText($full)
        if ($VerifyNoChanges) {
            foreach ($span in $spans[$path] | Sort-Object Start) {
                $line = $text.Substring(0, $span.Start).Split("`n").Count
                $comment = $text.Substring($span.Start, $span.Length).Trim().Split("`n")[0].Trim()
                Write-Output "${path}:${line}: $comment"
                $count++
            }
            continue
        }
        $bom = [IO.File]::ReadAllBytes($full)[0] -eq 0xEF
        [IO.File]::WriteAllText($full, (Remove-Spans $text @($spans[$path])), [Text.UTF8Encoding]::new($bom))
        $count += $spans[$path].Count
    }
    if ($VerifyNoChanges -and $count -gt 0) {
        Write-Output "$count comments. Remove them with: pwsh scripts/comments.ps1. Say what a comment said in a name or a test instead. A comment a tool reads belongs in the directives list at the top of scripts/comments.ps1."
        exit 1
    }
    if (-not $VerifyNoChanges) { Write-Output "Removed $count comments from $($spans.Count) files." }
}
finally {
    Pop-Location
}
exit 0
