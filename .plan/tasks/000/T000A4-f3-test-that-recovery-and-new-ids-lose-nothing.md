---
id: T000A4
title: Test that recovery and new ids lose nothing
kind: task
status: done
parent: T00092
labels: [test, core]
finished: 2026-12-26
---

# T000A4: Test that recovery and new ids lose nothing

The testing expert broke each of these by hand in v0.6, and no test noticed. The code is right today.

- When an interrupted change can't be undone, its journal is kept, so that the next command tries again.
- A new id is never one that an archived item has.
- When two branches make the same item, what's alike in both is told apart from what only has the same title.

They're in `storage/disk/journal.rs` (`undo`) and `change/renumber.rs` (`first_free`, `alike`).

## Done when

- Each has a test that fails with its line broken.
