---
id: T000BD
title: Say who has started what, as of the last fetch
kind: task
status: done
parent: T000B9
labels: [feature, core, tui]
assignees: [zach]
requires:
  - T000BC
started: 2026-12-29
finished: 2026-12-29
---

# T000BD: Say who has started what, as of the last fetch

If someone's start can be seen, in this clone or in what it last fetched, nobody should start the same item by accident.
This uses no network.

## Scope

- **`next`, `show`, and the terminal UI mark what someone else has started,** with where that was seen and how old it
  is.
- **`next --take` passes over it.** What it takes is otherwise chosen as before.
- **Starting it is refused without `--force`** when the start is in this checkout, another worktree, the fetched main,
  or a fetched branch that was pushed. The terminal UI asks whether to do it anyway.
- **The header says how far the fetched main is ahead,** in commits and in items.

## Out of scope

- Fetching, and refusing anything in the git hooks.

## Done when

- Tests have a start in each of the four places, refused, and then made with `--force`.

## Links

- Requires: [T000BC: Let only people the project knows hold up work](T000BC-27-let-only-people-the-project-knows-hold-up-work.md)
