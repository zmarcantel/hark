---
id: T00066
title: Show everything that's waiting, and for how long
kind: task
status: done
parent: T00035
labels: [feature, cli]
requires:
  - T0004B
finished: 2026-12-24
---

# T00066: Show everything that's waiting, and for how long

A wait that nobody looks at is forgotten. It's part of [the design](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md).

## Scope

- A list of all that's waiting, the oldest first: for what, why, for how long, and how much it holds.
- `standup` asks the owner of an event that's late whether it has come, and tells of a hold whose `review` has passed.
- A milestone's size and progress show what's waiting apart: "6 of 14 done, 5 waiting".

## Done when

- One command answers "what are we waiting for, and who should be asked?"
- Pausing work never looks like progress.

## Links

- Requires: [T0004B: Let work wait for an event or a hold](T0004B-3o-say-that-work-waits-on-something-outside-the.md)
