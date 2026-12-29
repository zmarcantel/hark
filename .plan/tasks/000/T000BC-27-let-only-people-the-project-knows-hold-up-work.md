---
id: T000BC
title: Let only people the project knows hold up work
kind: task
status: done
parent: T000B9
labels: [bug, core]
assignees: [zach]
started: 2026-12-29
finished: 2026-12-29
---

# T000BC: Let only people the project knows hold up work

Anyone can write in a branch that they've started every item, and hark believes it. In 0.7.0, a stranger's branch of
one commit that starts all three items of a plan, once fetched as `gh pr checkout` would, makes `hark next` say that
nothing is ready, and `--take` finds nothing. It's only in the clone that fetched it, but following the server would
bring it to everyone.

A claim is a branch or a change that marks an item as started. It's trusted if it may hold up someone else's work.

## Scope

- **Where a claim came from decides, never a commit's name or email,** as anyone can write those, yours included.
- **It's trusted if** it's on a branch of the project's own remote, where pushing takes permission; or if the commit was
  made in this clone, by git's own log of what was done here.
- **Anything else is shown and stops nothing:** one line for an item, however many there are. So is a claim that git's
  log no longer knows of.
- **A remote's branch is told by what was fetched, not by its name.** With `refs/pull/*/head` fetched to `origin/pr/*`,
  a pull request looks like a branch of the project's.
- **A claim you rebased is still yours,** and a stranger's that you rebased is still theirs.
- **A branch can't choose what counts as main.** `branches.main` in a checkout may be a stranger's, so it's read from the
  remote's default branch, and so is whatever else decides whom to trust.
- Someone else's claim is accepted by assigning them on main.

## Out of scope

- Asking a server whose a claim is: that's for Gerrit's changes and for pull requests from forks.

## Done when

- A test has the stranger's branch above, with the owner's own name and email, and `next` offers all three items.
- Tests have it fetched each way that git allows: straight to a branch, by `FETCH_HEAD`, pulled, from another remote,
  by hash, and as `origin/pr/12`.
- One has your own claim, before and after a rebase, and one a stranger's that you rebased.
- One has a checkout whose `config.yml` names another main.
