---
id: T0002F
title: Let `Fixes:` finish an item that hark itself started
kind: task
status: done
parent: T00028
labels: [git, bug]
started: 2026-12-22
finished: 2026-12-22
---

# T0002F: Let `Fixes:` finish an item that hark itself started

`hark status in-progress` changes the item's file. Staging only the code and committing with `Fixes:` is then refused,
because the file has unstaged changes, though they're hark's own. That's the way of working that the README suggests.

The refusal is there so that a commit never sweeps in an edit that its author left out, which still has to hold for
anything written by hand.

## Done when

- Starting an item, staging only the code, and committing with `Fixes:` finishes it.
- An edit by hand that isn't staged is still never swept in.
- A test does each.
