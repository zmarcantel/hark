---
id: T00096
title: Say when a trailer can't act in a sparse checkout
kind: task
status: done
parent: T00092
labels: [bug, core]
finished: 2026-12-26
---

# T00096: Say when a trailer can't act in a sparse checkout

With `git sparse-checkout set src`, a commit with `Fixes: T00001` is made, nothing is done, and nothing is said. With only part of `.plan/tasks` checked out, an item can be finished though it requires one that's open and not there, and `hark check` tells of errors that aren't. Large repositories are where sparse checkouts are usual.

## Done when

- Without the whole plan checked out, a commit with a trailer that would change the plan is refused, and the message says to run `git sparse-checkout add .plan`.
- A commit without one isn't held up, so a CI job that commits nothing to the plan can stay sparse.
- A shallow clone that has `.plan` works as any other, with a test: hark tells the two apart.
- `hark check` says that the plan isn't all there, and not that links are broken.
