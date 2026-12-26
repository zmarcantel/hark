---
id: T0007C
title: Read only the branches that changed
kind: task
status: done
parent: T00073
labels: [feature, core]
assignees: [zach]
started: 2026-12-25
finished: 2026-12-25
---

# T0007C: Read only the branches that changed

When main moves, every recent branch is read again. With 16,000 branches, `next` then took 2.4 seconds. It shouldn't depend on how much there is, but on how much has changed.

## Scope

- **What a branch said is kept by its tip,** and a branch is read again only when its tip moves, or when main has taken in some of it.
- **Which those are:** keep each branch's roots, which are its own commits whose parents are all on main. When main has only gone forward, list what's new on it: a branch with a root among those is read again. Main can't take in any part of a branch without a root of it.
- Everything is read again if main was rewritten, or if where a shallow clone is cut has changed.
- **Branches are listed without their dates,** which are read only for tips that moved. The dates open every commit.
- **`EverNamed`** goes through every commit asked about when main moves, and at first through all of history for plan files' names. Neither should.
- The first run reads the newest branches, up to a limit, says how many it left, and goes on with them next time.

## Out of scope

- Making `branches.json` smaller, which was 32 MB with 100,000 branches.

## Done when

- A test compares it with reading everything, over random histories of merges, merges in part, squashes, rebases, stacks, rewinds, and deletions.
- On a repository of 3,000 branches, main moving by a commit adds little to what `next` takes with nothing moved, and no more with ten times as many commits on the branches.

## Notes

Six people looked into this, and three of them came to the roots by themselves. Their prototypes, which weren't in hark, took 19 to 41 ms for main moving by a commit, with 3,000 branches, where hark's reads of git take some 520.

Since "Mean one thing by started and ready", a second `git log` reads what branches did to statuses. With 3,000 branches, `next` takes some 585 ms when main moves, and took 512 before. In a clone made with `--filter=tree:0`, that log fetches nothing, but `EverNamed` still fetches trees: `git::FETCHING_NOTHING` would stop it.

How it came out, for the release notes: with 3,000 branches of 20 commits, `hark next` after main moves takes 60 ms, and took 490 in 0.5.0; with 200 commits on each, 60 ms, and took 5.5 seconds. With nothing moved it's 40 ms. The first run is as long as it was: 0.8 seconds, and 5.7 with 200 commits on each.

`hark next`, `standup`, and `branch` say when there are more than the 5,000 branches that one run reads. The limit is on branches, not on their commits, so a first run over very long branches is still slow, once.
