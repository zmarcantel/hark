---
id: T00055
title: Read a config that has settings this hark doesn't know
kind: task
status: done
parent: T00053
labels: [feature, core]
finished: 2026-12-23
---

# T00055: Read a config that has settings this hark doesn't know

A setting in `.plan/config.yml` that hark doesn't know, or a value it doesn't, stops the whole plan being read. `gantt.workers: assigned` is new since v0.3.0, and does that to it.

## Design

- **A setting it doesn't know is a warning,** or an error that doesn't stop the plan being read if it's a slip for one that it does, as for fields.
- **A value it doesn't know is told of, and the setting is as if unset.**
- **But for `id_prefix`,** without which no id can be read: a wrong one still stops everything.

## Done when

- A plan with a made-up setting, and a made-up value for `gantt.workers`, lists, and says what it passed over.
