---
id: T00097
title: Release only what the tests passed
kind: task
status: todo
parent: T00092
labels: [chore, ci]
---

# T00097: Release only what the tests passed

`release.yml` waits for nothing in `test.yml`. Have it call it, and both of the jobs that publish need it.
