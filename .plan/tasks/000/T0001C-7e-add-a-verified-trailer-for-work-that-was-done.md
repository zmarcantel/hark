---
id: T0001C
title: Add a Verified trailer for work that was done before
kind: task
status: done
parent: T00003
labels: [feature]
assignees: [zach]
started: 2026-12-21
finished: 2026-12-21
---

# T0001C: Add a Verified trailer for work that was done before

Some items are finished by finding out, not by a change: T00003 is done once a run on GitHub passes, and the commit that
passed is already made. The next commit can record it, but `Fixes:` would say that commit did the work, and `Closes:`
reads as nearly the same.

`Verified: T00003` marks an item done, and says that its work was done before and has now been seen to hold.

- It's one of the default `trailers`, and marks items `done`, under the same rules as `Fixes:`: nothing under it is open,
  and what it requires is done.
- One commit can have both, such as `Fixes:` for what it does and `Verified:` for what was waiting on a check.
- `hark show` lists the commit under the word it used.
- `Fixes:` and `Closes:` stay as they are.
- The README and the skill say which to use when.
