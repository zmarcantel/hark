---
id: T0003E
title: Point out a search with its colon left out
kind: task
status: done
parent: T00028
labels: [bug, core]
assignees: [zach]
impact: M
started: 2026-12-23
finished: 2026-12-23
---

# T0003E: Point out a search with its colon left out

`impact<M` is taken for a word to look for, so it says that nothing matches. What was meant is `impact:<M`. The same goes for `estimate<=1d` and `due<2027-01-01`. The guide doesn't say how a search is written.

## Done when

- A field's name right before `<`, `>`, or `=` is an error that says how to write it, in the command line and the terminal UI. In quotes it's still a word.
- The guide says how to write a search.
