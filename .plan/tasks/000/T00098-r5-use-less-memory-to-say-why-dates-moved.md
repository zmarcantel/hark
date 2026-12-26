---
id: T00098
title: Use less memory to say why dates moved
kind: task
status: done
parent: T00092
labels: [bug, core]
finished: 2026-12-26
---

# T00098: Use less memory to say why dates moved

`forecast` and `report` with `--since` copy the whole plan for each change: 1.5 GB for 10,000 items and 2,000 changes.
