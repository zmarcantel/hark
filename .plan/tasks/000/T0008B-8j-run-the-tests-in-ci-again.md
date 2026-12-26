---
id: T0008B
title: Run the tests in CI again
kind: task
status: todo
parent: T00073
labels: [bug, ci]
---

# T0008B: Run the tests in CI again

`test.yml` has two jobs called `plan`, which GitHub should refuse. A second push to `main` also cancels the first one's run, so its trailers are never checked.

## Done when

- There's one `plan` job, for every way that the tests start, and a push to `main` cancels no other's.
- A mistake in a workflow is found before it's pushed.
- CI runs the suite with the clock set ahead, and nothing can hang it for hours.
