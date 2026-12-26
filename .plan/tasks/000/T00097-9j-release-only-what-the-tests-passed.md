---
id: T00097
title: Release only what the tests passed
kind: task
status: in-progress
parent: T00092
labels: [chore, ci]
assignees: [zach]
started: 2026-12-26
---

# T00097: Release only what the tests passed

`release.yml` waits for nothing in `test.yml`. Have it call it, and both of the jobs that publish need it.
