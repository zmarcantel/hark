---
id: T0008E
title: Don't blame the hooks for a trailer in a merge's message
kind: task
status: done
parent: T00073
labels: [bug, core]
finished: 2026-12-26
---

# T0008E: Don't blame the hooks for a trailer in a merge's message

A trailer in a merge's own message does nothing, and `hark check --commits` then says that the hooks didn't run.

## Done when

- hark says so after such a merge, and `check` gives no false cause.

## Out of scope

- Acting on it: that's for v0.6.1.
