---
id: T00039
title: Stop asking whether merged work is done once it goes on
kind: task
status: done
parent: T00028
labels: [cli, feature]
assignees: [zach]
started: 2026-12-22
finished: 2026-12-22
---

# T00039: Stop asking whether merged work is done once it goes on

When an item's branch is merged while the item is in progress, `hark check` and `hark standup` ask whether it's done.
If only part of it was merged, there's no way to answer "not yet", and they go on asking.

## Done when

- It isn't asked once there's a newer branch for the item, or a later commit that names it.
- A test does each.
