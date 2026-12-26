---
id: T000A5
title: Commit twice at once in one folder and keep both right
kind: task
status: done
parent: T00092
labels: [bug, core]
assignees: [zach]
started: 2026-12-26
finished: 2026-12-26
---

# T000A5: Commit twice at once in one folder and keep both right

Two commits made at the same time in one working tree, as coding agents may make, can each run hark's hooks while the other's are at work. From the git expert's audit of v0.6.

What went wrong in 0.6.0, of 60 commits made two at a time: 29 had nothing of the plan's change, which was left in the working tree with a warning.

- `git commit --amend` was refused, since the other `git commit` had the index locked.
- The branch had moved on to the other's commit.
- The hook asked for the last commit, and was given the other's: git does more after it makes a commit, before it runs `post-commit`. With no trailer in that one, nothing was done or said.
- `git commit FILE` reads the index before it locks it, and so can put back what was staged meanwhile. That's git's own, and is looked for afterwards.

## Done when

- Each commit has the changes that its own trailers ask for and no others, or is refused with the reason.
- A test makes several at once, many times over.
