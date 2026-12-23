---
id: T00031
title: Take the date in `status --on` for an item that already has that status
kind: task
status: done
parent: T00028
labels: [cli, bug]
started: 2026-12-22
finished: 2026-12-22
---

# T00031: Take the date in `status --on` for an item that already has that status

`hark status done ID --on DATE`, for an item that's done already, says "no change" and exits 0, and the date that was
given is ignored. The same goes for `in-progress`. Putting a date right then takes editing the file by hand.

## Done when

- The date is changed, and it says so.
- A test does it for started and for finished.
