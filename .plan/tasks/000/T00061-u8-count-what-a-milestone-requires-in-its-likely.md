---
id: T00061
title: Count what a milestone requires in its likely date
kind: task
status: done
parent: T00060
labels: [bug, core]
finished: 2026-12-24
---

# T00061: Count what a milestone requires in its likely date

The schedule looks only at what the work under a milestone requires. What the milestone itself requires is left out until everything under it is done, so it's called on track when it can't be.

A release is due January 5. It requires a piece of 20 days that's elsewhere, and has one day's task of its own, each with someone to do it. It's "on track: likely done 2026-12-23". Once its own task is done, it's "at risk: likely done 2027-01-19".

## Scope

- Anything with open work under it ends no sooner than what it requires, and so does what requires it.
- `is:at-risk`, `standup`, and the Gantt chart go by that.

## Done when

- In that plan, the release is at risk from the start, and likely done on the same day before and after its own task is.
- What's under a milestone still doesn't wait for what the milestone requires.
