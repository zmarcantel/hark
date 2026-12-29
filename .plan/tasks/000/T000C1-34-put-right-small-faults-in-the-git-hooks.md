---
id: T000C1
title: Put right small faults in the git hooks
kind: task
status: done
parent: T000B9
labels: [bug, hooks]
assignees: [zach]
started: 2026-12-29
finished: 2026-12-29
---

# T000C1: Put right small faults in the git hooks

What came up while v0.7 was made. None of it loses work in the plan.

## Scope

- `hark hooks install` where `core.hooksPath` is set for the whole machine.
- `git rebase --root` ends in git's own error.
- Notes and a merge's `mergetag` are lost when renumbering makes a commit again.
- A fast-forward to a merge that was made without the hooks makes that merge again when it renumbers.
- `hooks install` says "added to what was there" where it replaced its own.

## Done when

- Each has a test that fails without its fix, or a line under Notes that says why it stays.

## Notes

A merge of a signed tag that's signed itself still loses its `mergetag` when it's made again: git has no way to sign a commit with one in it but by making the merge.
