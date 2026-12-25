# Project

This repository was made from the `enpaze/starter` template. The template brings no stack: no language, framework, package manager or build tool. It brings only the checks that fit any stack.

## Stack

None yet. When you choose one:

- Add its format, lint, type and test commands to `scripts/check.ps1`, each as a step with a fix in `$fixes`. CI runs every step.
- Add its package ecosystem to `.github/dependabot.yml`, with the `chore` prefix the other entry uses.
- Add its build output and caches to `.gitignore`.
- Replace this section with the stack, and add a project structure section once folders exist.

## Before you finish

- Run `pwsh -NoProfile -File scripts/check.ps1`. CI runs the same script, and the `ci` check fails when it fails.
- Changed what a user sees? Drive it with the [verify skill](.agents/skills/verify/SKILL.md), and add or update its feature in `.agents/skills/verify/features/`.
- Say what you could not verify.

## Conventions

- Write no code comments. `scripts/comments.ps1 -VerifyNoChanges` fails on any comment in a file type it knows, except a directive that a tool reads, such as a shebang or `// @ts-check`. `scripts/comments.ps1` removes them. Put what a comment would say in a name or a test. A new directive that a tool needs belongs in the `$directives` list at the top of `scripts/comments.ps1`.
- Branches follow [Conventional Branch](https://conventionalbranch.org): `feat/<description>`, `fix/<description>`, `chore/<description>`, `hotfix/<description>`, `release/v<version>`.
- Pull request titles follow [Conventional Commits](https://www.conventionalcommits.org). The squash merge makes the title the commit on `main`. `scripts/conventional.ps1 -Title <title> -Branch <branch>` checks both, and CI runs it on every pull request.
- Merge only by squash. Turn on auto-merge with `gh pr merge --auto --squash`, and the pull request merges when the `ci` check passes.
- The scripts in `scripts/` are PowerShell 7, which every GitHub runner has. `scripts/test-scripts.ps1` tests them, and `scripts/check.ps1` runs those tests.
