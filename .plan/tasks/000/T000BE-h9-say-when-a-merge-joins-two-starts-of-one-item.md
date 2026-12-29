---
id: T000BE
title: Say when a merge joins two starts of one item
kind: task
status: done
parent: T000B9
labels: [feature, hooks]
assignees: [zach]
started: 2026-12-29
finished: 2026-12-29
---

# T000BE: Say when a merge joins two starts of one item

Two people each start an item and neither has pushed. The second to push has to pull first, and the merge is clean:
`assignees` has both, and nothing says so.

## Scope

- After such a merge, the hook says `T00001 was started by both @ana and @ben`. It's a note, and stops nothing.
- Two people who were both assigned before either branch parted aren't named.

## Done when

- Tests have a merge that says it, one that doesn't, and a rebase.
