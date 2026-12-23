---
id: T00034
title: Make `hark standup` tell the whole story
kind: task
status: done
parent: T00028
labels: [cli, feature]
started: 2026-12-22
finished: 2026-12-22
---

# T00034: Make `hark standup` tell the whole story

A standup could say that nothing was going on when plenty was:

- **Blocked** counts only work that's assigned to someone, so it said "nothing" while an item was waiting.
- **In progress** can't see work that was started on a pushed branch. With three people in the middle of something, it
  said "nothing", and offered the same three items as ready to start.
- For one person, work they started without being assigned to it is left out.
- **The date** is never mentioned, though "will we make it?" is what a standup is asked.

## Done when

- Blocked work is there whoever has it, or nobody.
- Work under way on a branch that git knows of is shown as that, and not as ready.
- It says what's due and whether it's at risk.
- A test covers each.
