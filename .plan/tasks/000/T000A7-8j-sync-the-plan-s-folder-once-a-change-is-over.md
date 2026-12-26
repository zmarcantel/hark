---
id: T000A7
title: Sync the plan's folder once a change is over
kind: task
status: done
parent: T00092
labels: [bug, core]
finished: 2026-12-26
---

# T000A7: Sync the plan's folder once a change is over

The journal of a change is removed at its end, but the folder isn't synced after. If the power goes just then, the journal may be back, and the next command would undo a change that was reported as made. From the Rust expert's audit of v0.6, by reading: nobody has seen it.

## Done when

- The folder is synced after the journal is removed, on systems that can.
- What that costs each command is measured.
