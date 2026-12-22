---
id: T0001A
title: Should the skill use a hark that's on your PATH?
kind: decision
status: done
parent: T0000A
labels: [skill]
finished: 2026-12-21
---

# T0001A: Should the skill use a hark that's on your PATH?

The skill runs its own copy: the version it was released with, checked against a checksum. Someone who has installed
`hark` then has two, which can be of different versions.

## Options

- **Only its own**, as now. What the skill's text says always matches the program, and nothing else on `PATH` is run.
- **The one on `PATH`, if it's new enough**, and its own otherwise. One program, and nothing to download, but it runs
  whatever is called `hark` there, and that may be newer than the text.

## Outcome

The one on `PATH`, when it's fit to use; the skill's own copy otherwise.

- It's used if it's at least the version the skill is pinned to, and compatible with it: the same major version, or
  the same minor version before 1.0.
- A `PATH` entry that isn't a whole path, or that's inside the repository, is passed over: a clone could put a
  program of its own there, and running it would run the clone's code.
- What's found has to answer `--version` as hark does, or it isn't used.
- Older than the pin, or not compatible, and the skill fetches its own, checked against its checksum, as before. An
  agent working out which options an older hark lacks would be guessing.
