---
id: T0001A
title: Should the skill use a hark that's on your PATH?
kind: decision
status: todo
parent: T0000A
labels: [skill]
---

# T0001A: Should the skill use a hark that's on your PATH?

The skill runs its own copy: the version it was released with, checked against a checksum. Someone who has installed
`hark` then has two, which can be of different versions.

## Options

- **Only its own**, as now. What the skill's text says always matches the program, and nothing else on `PATH` is run.
- **The one on `PATH`, if it's new enough**, and its own otherwise. One program, and nothing to download, but it runs
  whatever is called `hark` there, and that may be newer than the text.

## Outcome
