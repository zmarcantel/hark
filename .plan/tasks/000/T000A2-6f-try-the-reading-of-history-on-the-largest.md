---
id: T000A2
title: Try the reading of history on the largest repositories
kind: task
status: done
parent: T00073
labels: [test, core]
finished: 2026-12-26
---

# T000A2: Try the reading of history on the largest repositories

All that hark reads of git's history was tried on made-up repositories, of up to 150,000 commits. Real ones have what nobody makes up: a million commits, thousands of branches, tens of thousands of authors, and trailers of their own, such as the kernel's `Fixes: 1a2b3c4d5e6f ("subject")`, which names a commit.

## Done when

- Each command that reads history, and each hook, was timed on Linux and vscode with a plan added, the first time and after.
- What hark finds there was compared with what git says.
- Whatever is wrong or too slow is mended, or has a task.
