---
id: T00041
title: Say so when a rebase breaks the plan
kind: task
status: done
parent: T00028
labels: [bug, git]
assignees: [zach]
impact: S
started: 2026-12-23
finished: 2026-12-23
---

# T00041: Say so when a rebase breaks the plan

After a merge, hark says if the plan is broken though each side was fine. After `git pull --rebase` it doesn't, and only the push is refused.

## Done when

- A rebase says the same as a merge does, with a test.
