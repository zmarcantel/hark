---
id: T00077
title: Say where you were in catchup, with --mine
kind: task
status: done
parent: T00073
labels: [feature, cli]
assignees: [zach]
started: 2026-12-25
finished: 2026-12-25
---

# T00077: Say where you were in catchup, with --mine

`hark catchup` says what others did while you were away. It doesn't say where you had got to, though the plan and git have it. Someone who works alone gets "Nothing that has to do with it changed."

## Scope

- **`hark catchup --mine`** begins with where you were, and goes on to the rest of the catch-up as it is now:
  - each item you have in progress, with the last paragraph of its Notes and its last commit or two;
  - with none in progress, the last one you finished;
  - the first three from `next`.
- **It's on by itself for someone alone,** which is when `people.yml` has one person or none. With more than one, it's only when asked for.
- **`--for HANDLE --mine`** is the same for someone else.
- For someone alone, the line that nothing changed is left out.
- Long notes are cut to a few lines, and only the most recent few items are shown in full, unless `--all` asks.
- The JSON has the same.
- The guide and the skill say so.

## Out of scope

- Anything new kept in the plan, or read from git.

## Done when

- Tests have someone back after a break: alone with something in progress, alone with nothing in progress, and one of several, with `--mine` and without.
