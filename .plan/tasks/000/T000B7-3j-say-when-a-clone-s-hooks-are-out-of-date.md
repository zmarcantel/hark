---
id: T000B7
title: Say when a clone's hooks are out of date
kind: task
status: done
parent: T0007F
labels: [feature, cli]
finished: 2026-12-26
---

# T000B7: Say when a clone's hooks are out of date

The hooks are written into each clone by `hark hooks install`, and stay as they were when hark is upgraded. Fixes in them do nothing until they're installed again, and nothing says so.

## Scope

- hark compares this clone's hooks, and its line in `.git/info/attributes`, with what it would install now, and says to run `hark hooks install` where they differ.
- It's said where someone will see it, and not in the output of every command.
- Only hark's own part of each hook counts, not what else is there.

## Out of scope

- Upgrading hark itself, or the skill.
- Installing hooks in a clone that has none.
- Finding other clones.

## Done when

- Tests have hooks from an older hark, ones that are up to date, a clone with none, a worktree, and hooks of one's own around them.
- The guide says when it's told of.
