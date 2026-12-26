---
id: T0008A
title: Leave other people's hooks able to refuse
kind: task
status: done
parent: T00073
labels: [bug, core]
finished: 2026-12-25
---

# T0008A: Leave other people's hooks able to refuse

A project's own `commit-msg` or `prepare-commit-msg` that refuses by its last command's status stops refusing once hark's part is after it. And after a hook with an indented `exec` or `exit`, hark's part never runs, though install says that it was added.

## Done when

- Each of the seven hooks refuses after `hark hooks install` whatever it refused before.
- hark's part runs with the hooks that the pre-commit tool, husky, and lefthook write, or install says that it can't.
- The release notes say to run `hark hooks install` again.
