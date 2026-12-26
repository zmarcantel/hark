---
id: T000A3
title: Find an item's commits without searching all of history
kind: task
status: done
parent: T00092
labels: [bug, core]
assignees: [zach]
started: 2026-12-26
finished: 2026-12-26
---

# T000A3: Find an item's commits without searching all of history

`hark show` searches every commit message in history for the item's id. That's 1.5 s on vscode, with 174,000 commits, and some 25 s on Linux, with 1.5 million, for each item and each time.

`hark check` does the same search for each finished item whose finishing commit was reverted in the last 90 days, one after another. On Linux's history with its `Fixes:` lines made to name 99,000 tasks, that's 33 items, and more than ten minutes. 0.5 does so too.

One pass over all 1.5 million messages that reads their trailers takes git 14 s. So what each commit names can be read once, kept in the clone as `names.txt` is, and added to as commits come.

## Done when

- On Linux's history, made into a hark repository in that way, `hark show` and `hark check` each take under two seconds once it's been read, and the first time under a minute.
- Neither searches the history once for each item.
- They find the same commits as before, there and on vscode.

## Notes

Measured on Linux's history with 0.6.0 and with this: `docs/speed.md` has the figures. `check` took 239 s each time, and not the ten minutes and more that were guessed here at first.
