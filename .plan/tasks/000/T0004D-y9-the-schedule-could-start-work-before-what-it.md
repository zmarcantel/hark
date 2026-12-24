---
id: T0004D
title: The schedule could start work before what it requires was done
kind: task
status: done
parent: T00053
labels: [bug, core]
impact: L
finished: 2026-12-23
---

# T0004D: The schedule could start work before what it requires was done

With two or more workers, and one of them idle, the Gantt chart could start an item before what it requires was finished.
Of 250 made-up plans, each shared among 1, 2, 3, and 50 workers, 161 of the 1,000 schedules had it. The likely dates in the
standup, and what's at risk, came from the same schedule, and so could be too early: three days' work and then eight, among
three workers, was promised two days before it could be done.

An idle worker looked ahead to when something could next start, and put all that starts then up for anyone. Someone free
sooner took it at once.

## Done when

- Nothing starts before all it requires is done, however many workers there are.
