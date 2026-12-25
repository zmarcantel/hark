---
id: T00058
title: Find and show a team's work
kind: task
status: done
parent: T00050
labels: [feature, cli]
requires:
  - T00057
finished: 2026-12-25
---

# T00058: Find and show a team's work

## Scope

- `team:ux.mobile` with all below it, `team:=ux.mobile` without, and `team:none`. In a plan with a group of labels named `team`, `team:` goes on meaning that until there's a `teams.yml`.
- `--team` for `standup`, `next`, and `people`: your teams, or the one that's named. `--everyone` is what `standup --team` was. In a plan with no teams, `--team` is still everyone.
- For someone in no team, `--team` says so, and tells of `--everyone`.
- What a team has and nobody has taken, with how long it's been there.
- Counts of what's below your level, and of what's untaken one level up.

## Done when

- A team's lead can see what's untaken with one command.
- Someone at the top of a deep tree isn't shown all that's under them.

## Links

- Requires: [T00057: Add teams: their file, and a field on items](T00057-e0-add-teams-their-file-and-a-field-on-items.md)
