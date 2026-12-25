# Starter

A template for a repository that coding agents can work in from the first commit, whatever the stack. It brings no language or framework, only checks that fit any of them. CI fails on code comments, on a feature without a working driver, and on a pull request whose title or branch is not conventional.

## Start a project

```sh
gh repo create enpaze/<name> --private --template enpaze/starter --clone
cd <name>
pwsh scripts/setup-repo.ps1
```

GitHub does not copy settings or rulesets from a template, so `setup-repo.ps1` applies them. It sets squash merges titled by the pull request, auto-merge, and deleting branches after merge. It also adds the `main` ruleset in `.github/rulesets/main.json`, which needs a pull request and the `ci` check. GitHub allows auto-merge and rulesets on public repositories, and on private ones only on a paid plan. On a private repository of a free organization, the script applies what it can, then names what GitHub refused.

Then choose a stack, and follow the Stack section of [AGENTS.md](AGENTS.md) to add its checks.

## What it checks

| Check | Where | What fails it |
| --- | --- | --- |
| `check` | `scripts/check.ps1` | A code comment, a feature in the map whose driver fails or is incomplete, or a broken script. Each stack's own format, lint, type and test steps go here too. |
| `conventional` | `scripts/conventional.ps1` | A pull request title that is not a Conventional Commit, or a branch that is not a Conventional Branch |
| `workflows` | actionlint and zizmor | A broken or unsafe workflow |
| `ci` | all of the above | Any of them. It is the one check that the ruleset requires. |

`scripts/comments.ps1` knows the comment syntax of shell, Python, Ruby, the C family, Java, Kotlin, C#, Go, Rust, Swift, JavaScript and TypeScript, PHP, CSS and its preprocessors, SQL, Lua, Haskell, Lisps, F#, PowerShell, YAML, TOML, HTML and XML, batch files, INI, `.editorconfig` and the Git and Docker ignore files. It skips strings, and it keeps directives that tools read.

## The feature map

[The verify skill](.agents/skills/verify/SKILL.md) holds the feature map, which starts empty. Each feature names a driver: a command that starts the app, does what a user does, and fails when the result is wrong. CI runs every driver.

## Commands

```sh
pwsh scripts/check.ps1
pwsh scripts/check.ps1 -Step comments
pwsh scripts/comments.ps1
pwsh scripts/features.ps1 -Feature <id>
pwsh scripts/conventional.ps1 -Title "feat: add the theme key" -Branch feat/theme-key
```
