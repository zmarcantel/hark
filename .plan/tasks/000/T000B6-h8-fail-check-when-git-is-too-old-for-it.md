---
id: T000B6
title: Fail check when git is too old for it
kind: task
status: done
parent: T00092
labels: [bug, cli]
assignees: [zach]
started: 2026-12-26
finished: 2026-12-26
---

# T000B6: Fail check when git is too old for it

With git before 2.37, `check` can't look at recent merges, and passed with only a warning, which nobody sees in CI.

## Scope

- `check` has it as an error, in its text, its JSON, and with `--new`. Other commands go on with the warning.

## Out of scope

- Finding recent commits in another way with an older git.

## Done when

- With an older git, `check` exits 1 and says why. Outside a repository, it doesn't mind which git there is.
