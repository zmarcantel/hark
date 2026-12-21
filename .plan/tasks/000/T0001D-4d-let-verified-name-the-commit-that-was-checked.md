---
id: T0001D
title: Let Verified name the commit that was checked
kind: task
status: done
parent: T00003
labels: [feature]
assignees: [zach]
started: 2026-12-21
finished: 2026-12-21
---

# T0001D: Let Verified name the commit that was checked

`Verified: T00003 79c137a` also says which commit was seen to hold, so that the item leads to the work and not only to
the commit that recorded it. Naming one is optional, and without it nothing is assumed: the commit before isn't always
the one that was checked.

- Only `Verified:` takes a commit, by its hash. It belongs to the item before it, so one line can name several of each:
  `Verified: T00003 79c137a, T00009 abc1234`.
- The commit is refused if there's no such commit, or it isn't in the branch's history.
- `hark show` lists both: the one that recorded it as `Verified:`, the one that was named as `Verified as of:`.
- Squashing and rebasing give commits new hashes. A hash that's no longer in the history is shown as it was written, and
  isn't a problem to `hark check`.
- When the named commit is reverted, `hark check` asks whether to reopen the item, as for one that fixed it.
