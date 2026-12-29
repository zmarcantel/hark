---
id: T0007D
title: Show the questions that are asked on branches
kind: task
status: done
parent: T000B9
labels: [feature, core]
assignees: [zach]
requires:
  - T0007B
started: 2026-12-29
finished: 2026-12-29
---

# T0007D: Show the questions that are asked on branches

A question that someone asks on a branch can't be seen on main until it's merged. `hark review` shows it, to those who know which branch to look at. An agent may wait for an answer that nobody knows is wanted.

## Scope

- **`next`, `standup`, and the terminal UI's decisions** have the open decisions that only branches have, in a section of their own, each with its branch.
- Its heading says that it's as of the last fetch, and how many branches weren't read. It's never called complete, and main's counts leave them out.
- **`hark show`** of an id that only branches have says which. Two may have the same id for different items.
- They're only read: a question is answered on its branch.

## Out of scope

- Other new items on branches.

## Done when

- Tests have a question on one branch, the same id on two, and one that main has since.

## Links

- Requires: [T0007B: Mean one thing by started and ready](T0007B-5c-mean-one-thing-by-started-and-ready.md)
