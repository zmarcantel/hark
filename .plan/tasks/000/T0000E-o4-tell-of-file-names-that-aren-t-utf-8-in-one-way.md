---
id: T0000E
title: Tell of file names that aren't UTF-8 in one way
kind: task
status: done
parent: T0000B
labels: [bug]
assignees: [zach]
finished: 2026-12-21
---

# T0000E: Tell of file names that aren't UTF-8 in one way

On Linux a file under `.plan/tasks/` can have a name that isn't UTF-8. Some places pass over it, and others show it with
`�` in it. `check` should name it once, as a problem, and everything else leave it be.
