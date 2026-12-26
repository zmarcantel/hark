---
id: T00093
title: Act on the trailers in a merge's message
kind: task
status: done
parent: T00092
labels: [feature, core]
assignees: [zach]
started: 2026-12-26
finished: 2026-12-26
---

# T00093: Act on the trailers in a merge's message

`git merge --no-ff t -m $'Merge t\n\nFixes: T00001'` finishes nothing. Since v0.6, hark says so after the merge, with the command to run; it should do it. A commit with two parents goes to `post_merge` and never to `act_on_commit` (`hooks/commit.rs`), and `commit-msg` is passed over while a merge is on.

GitHub's merge button runs no hooks, so its merges stay with `hark check --commits`.

## Done when

- A trailer in a merge's message acts as in any commit, once the merge's ids are settled, and lands in the merge commit.
- It holds for a plain merge, one with conflicts, `--no-commit`, and one of several branches.
- One that can't act is told of, and the merge is kept.
