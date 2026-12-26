---
id: T00076
title: Fail CI when a commit's trailer did nothing
kind: task
status: done
parent: T00073
labels: [feature, cli, ci]
assignees: [zach]
started: 2026-12-25
finished: 2026-12-25
---

# T00076: Fail CI when a commit's trailer did nothing

A `Fixes: T00012` acts through the git hooks. In a commit made where they don't run, as in a clone without them or by GitHub's merge button, it does nothing, and `hark check` doesn't say so: the item stays open and CI passes.

## Scope

- **`hark check` reads the trailers of the commits it's given,** and it's an error if one asked for a change that its item doesn't have, with the command that makes it. Only those commits are read, never the whole history, and `next` doesn't look at all.
- **What's given** is what's new since the main branch, on a branch, and what's new since the last push, on the main branch. A squash can take its trailer from a pull request's description, which nothing on the branch would show.
- **Not an error:** a commit that's reverted among those given, an item that was reopened after the commit, or one that has another id since.
- **Our own CI does this,** on pull requests and on `main`.
- **The guide says** that a trailer needs the hooks, that this is what catches one that had none, and has the workflow to copy. So does the skill, where it speaks of trailers.

## Out of scope

- Making the changes: the error names the command, and someone runs it.
- Trailers that git doesn't read as such, as in the middle of a squash's message.

## Done when

- Tests have a trailer that did nothing: on a branch, on the main branch after a merge, and after a squash with the branch gone. Each fails the check and names the item and the commit.
- Tests have each of the cases that aren't errors.
- Our CI runs it on both.
