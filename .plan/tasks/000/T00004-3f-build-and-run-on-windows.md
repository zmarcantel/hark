---
id: T00004
title: Build and run on Windows
kind: task
status: dropped
parent: T00001
labels: [ci, windows, feature]
assignees: [zach]
---

# T00004: Build and run on Windows

The Windows code has been type-checked for both architectures, but never linked. The `windows` job in `tests` builds it
and makes a plan with it. The build has to pass. What the program does there is shown, and the README calls it untested
until someone has used it.

If it can't be made to build without much trouble, Windows is dropped from v0.1, the README, and the release workflow.

## Notes

Dropped on 2026-12-21: no available hardware
