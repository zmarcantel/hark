---
id: T0002E
title: Say so when a merge leaves a plan that can't be read
kind: task
status: todo
parent: T00028
labels: [git, bug]
---

# T0002E: Say so when a merge leaves a plan that can't be read

Two changes that are fine alone can break the plan together: one side finishes an item while the other makes it require
open work. The merge is made, a push goes through, and whoever pulls next finds that `hark standup` and the rest refuse
to read the plan. An ordinary commit with the same mistake is refused.

## Done when

- A merge that breaks the plan says what's wrong and how to put it right.
- The broken plan isn't pushed without a word.
- Tests cover both.
