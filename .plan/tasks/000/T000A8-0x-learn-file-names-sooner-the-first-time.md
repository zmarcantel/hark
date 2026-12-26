---
id: T000A8
title: Learn file names sooner the first time
kind: task
status: done
parent: T00092
labels: [bug, core]
finished: 2026-12-26
---

# T000A8: Learn file names sooner the first time

The first `hark since` in a clone reads every name that an item's file ever had, and keeps them in `names.txt`. On Linux's history, made into a hark repository with 99,000 tasks, that takes git 95 s, once. After that it's a second or two.

## Done when

- What git spends the time on is written down here.
- The first run there takes under half a minute, or the hooks do it in the background and `since` says what it's waiting for.
- It finds the same names as before.

## Notes

What git spent the time on was merges: with `-c`, it compares each with all of its parents. Reading the names in Linux's history took git 101.7 s so, and 27.8 s with `--diff-merges=first-parent`. The names found are byte for byte the same. The first `hark since` there took 82 s in 0.6.0, and takes 27 s now.
