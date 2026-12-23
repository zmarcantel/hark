---
id: T00032
title: Work out what's at risk with the number of workers that's set
kind: task
status: done
parent: T00028
labels: [core, bug]
started: 2026-12-22
finished: 2026-12-22
---

# T00032: Work out what's at risk with the number of workers that's set

What's "at risk" is always worked out as if one person did the whole plan in order, whatever `gantt.workers` says. For a
team, nearly every date is then at risk, while the Gantt chart shows the same milestone finishing in time.

## Done when

- `is:at-risk`, Now, and the Gantt chart agree for any number of workers.
- A test has a date that one worker misses and three make.
