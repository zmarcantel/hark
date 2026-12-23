---
id: T00030
title: Start `--since DATE` from this branch, not one merged into it
kind: task
status: done
parent: T00028
labels: [cli, bug]
started: 2026-12-22
finished: 2026-12-22
---

# T00030: Start `--since DATE` from this branch, not one merged into it

`hark since DATE` and `hark standup --since DATE` begin at the newest commit before the date on any branch that has been
merged. If that was a side branch, what the main line already had by then is reported as new: eight items finished, in
one case, where four were.

## Done when

- It begins at the last commit before the date on the branch's own line.
- A test has a side branch with the newer commit.
