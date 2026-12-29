---
id: T000C2
title: Put right small faults in reading a repository
kind: task
status: done
parent: T000B9
labels: [bug, core]
assignees: [zach]
started: 2026-12-29
finished: 2026-12-29
---

# T000C2: Put right small faults in reading a repository

What came up while v0.7 was made.

## Scope

- `hark new` in a clone without trees (`--filter=tree:0`) fetches from the remote.
- `hark check` asks git for the same directory several times.
- Braces in teams or people that quote an unknown number.
- An old branch that was squashed into main and never deleted may show an item that was reopened as in progress. This
  one hasn't been seen to happen: try it first.

## Done when

- Each has a test that fails without its fix, or a line under Notes that says why it stays.
