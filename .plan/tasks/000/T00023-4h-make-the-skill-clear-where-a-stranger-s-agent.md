---
id: T00023
title: Make the skill clear where a stranger's agent had to guess
kind: task
status: done
parent: T0000A
labels: [skill, docs]
assignees: [zach]
finished: 2026-12-21
---

# T00023: Make the skill clear where a stranger's agent had to guess

An agent given only the skill, in a repository that had never had hark, did what was asked, and `hark check` was
clean. It found places where the skill left it guessing:

- "Ask two things first" (the id prefix and the git hooks) isn't in the list of what's the user's to decide, and
  nothing says what to do when the user can't be asked. The prefix can't change later.
- `hark init --yes` adds the user to `people.yml`, but the skill counts adding people as the user's call. Say whether
  to pass `--no-me` until they agree, or make it one of the questions `init` asks first.
- `hark init` isn't in the skill's tables of commands, only in the prose about starting a plan.
- The skill says to change the plan only through hark's commands, bodies included, and also to update
  `.plan/README.md`, which no command writes. Say that file is edited by hand.
- A `--dry-run` of `new` shows file names with a random part that the real run doesn't use.
