---
id: T0003D
title: Ask only tasks for a label from a required group
kind: task
status: done
parent: T00028
labels: [core, tui, bug]
assignees: [zach]
impact: S
started: 2026-12-22
finished: 2026-12-22
---

# T0003D: Ask only tasks for a label from a required group

A group of labels can be required, so that every open item has one of its labels. That was asked of milestones and
decisions too, where a group such as `type: [bug, feature]` has nothing that fits, so an open milestone was warned
about for as long as it was open, and the terminal UI wouldn't make one without a type.

## Done when

- `hark check` asks only tasks, and so do the terminal UI's forms. Others may still have one.
- A test does each.
