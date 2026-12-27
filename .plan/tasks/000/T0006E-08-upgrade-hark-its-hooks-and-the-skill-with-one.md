---
id: T0006E
title: Upgrade hark, its hooks, and the skill with one command
kind: task
status: dropped
parent: T00062
labels: [feature, cli]
---

# T0006E: Upgrade hark, its hooks, and the skill with one command

Upgrading is a command for hark, another for the hooks in each clone, and two for the skill. For someone who isn't a developer, that's a call to a colleague. It's worth having before the format next changes in a plan that people share.

## Done when

- One command upgrades hark however it was installed, the hooks in this clone, and the skill, and says what it did.
- It only does so when asked.

## Notes

Dropped on 2026-12-26: It can't be done well: hark knows only the copy that's running, and not the others that cargo, the skill, or a venv may have. Saying that a clone's hooks are out of date is a task of its own.
