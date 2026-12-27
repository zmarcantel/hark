---
id: T00085
title: Start a branch from the terminal UI
kind: task
status: done
parent: T0007F
labels: [feature, tui]
assignees: [zach]
started: 2026-12-27
finished: 2026-12-27
---

# T00085: Start a branch from the terminal UI

`hark branch T00001` makes a branch for an item, goes to it, and claims the item. In the terminal UI that takes leaving it.

## Scope

- **`b` on an item** does what `hark branch` does, and it's among ctrl+p's commands. It says which branch it will make, and asks.
- Where the item has a branch already, it goes to that one.
- **Files change under the terminal UI** when it goes to another branch. What someone is typing isn't lost, and undo doesn't reach back over it.
- What git refuses, as when changes would be lost, is said as git says it, and nothing has changed.

## Done when

- Tests have a new branch, one that's there already, one that git refuses, and one with text half typed.
