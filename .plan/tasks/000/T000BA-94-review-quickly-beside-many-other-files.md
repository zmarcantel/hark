---
id: T000BA
title: Review quickly beside many other files
kind: task
status: done
parent: T000B9
labels: [bug, core]
assignees: [zach]
started: 2026-12-29
finished: 2026-12-29
---

# T000BA: Review quickly beside many other files

`hark review` takes 13 s in a repository with 100,000 files beside the plan, and should take a fraction of a second.

`git diff <commit> -- .plan` compares the files in the checkout with a commit, and took 4.1 s there, all of it git's own
work. `hark review` runs it four times. Without the path it took 0.07 s.

Measured on a Mac with git 2.54.0: a plan of 1,000 items from `scripts/speed/convert`, with 100,000 small files added
under `src/` in one commit. The same plan without them: 0.3 s.

## Scope

- **Ask git two smaller questions** in place of the slow one: `git diff --cached <commit> -- .plan` for what's staged, and
  `git diff-files -- .plan` for what isn't. Each took 0.01 s there. A file may be named by both.
- **Ask once for each commit,** not twice: `history/review.rs` reads the same two commits again for `ends`.
- **Look at the others that compare a checkout with a commit:** those that also call `plan_at` in `history/forecast.rs`,
  `history/worktrees.rs`, and `hooks/mod.rs`.

## Out of scope

- Why git is slow at this.

## Done when

- `hark review` prints the same as before, with changes that are committed, staged, unstaged, untracked, and deleted.
- It's measured before and after on such a repository, which a script in `scripts/speed/` can make.
