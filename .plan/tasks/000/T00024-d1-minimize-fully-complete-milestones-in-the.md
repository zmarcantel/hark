---
id: T00024
title: Minimize/filter fully-complete milestones in the outline
kind: task
status: done
parent: T0000A
labels: [tui, feature]
owner: zach
assignees: [zach]
finished: 2026-12-21
---

# T00024: Minimize/filter fully-complete milestones in the outline

If you have `v0.1.0` as a milestone (as we do here), when that milestone is done it is always at the top and taking up space.
We should by default automatically minimize and/or filter top-level items in the `Outline` view if they are completed.

This way, the `Outline` remains forward-looking rather than showing *everything*.
