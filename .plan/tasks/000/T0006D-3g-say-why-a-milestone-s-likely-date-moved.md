---
id: T0006D
title: Say why a milestone's likely date moved
kind: task
status: done
parent: T00035
labels: [feature, cli]
requires:
  - T0004B
finished: 2026-12-24
---

# T0006D: Say why a milestone's likely date moved

When a launch's likely date changes, someone asks why, and finding out means comparing the plan by hand. `hark catchup` ([T00051](T00051-y1-say-what-happened-while-you-were-away.md)) will tell it for someone back from time away. This is the part that doesn't need teams.

## Done when

- For a milestone and a day or a tag to start from, one command shows its old likely date, its new one, and what moved it: estimates, work added or dropped, and waits added, changed, or ended.
- What it requires elsewhere counts too.

## Links

- Requires: [T0004B: Let work wait for an event or a hold](T0004B-3o-say-that-work-waits-on-something-outside-the.md)
