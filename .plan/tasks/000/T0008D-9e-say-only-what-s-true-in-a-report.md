---
id: T0008D
title: Say only what's true in a report
kind: task
status: done
parent: T00073
labels: [bug, cli]
finished: 2026-12-26
---

# T0008D: Say only what's true in a report

From the audit and the test panel:

- The first sentence plays down milestones that are due and have no likely date, and `late` in the JSON doesn't agree with its milestones.
- Work finished on time is given as the reason for a delay.
- `--since` a time before the first commit fails, where `hark since` starts from the beginning.
- `--where` counts items that it hides.

## Done when

- Each is right, and has a test that fails without the fix.
- Tests hold what a report's reasons say of people, with and without `--people`, and its days late and moved, worked out by hand.
