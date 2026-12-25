---
id: T00049
title: Show how much work each person and team has
kind: task
status: done
parent: T00050
labels: [feature, cli, tui]
assignees: [zach]
requires:
  - T0004F
  - T00057
started: 2026-12-25
finished: 2026-12-25
---

# T00049: Show how much work each person and team has

`hark people` counts items, not days, and can't be narrowed to a team. Who has too much, and who has nothing, takes a script.

It goes with [T00036: Schedule work by who does it](T00036-w4-schedule-work-by-who-does-it.md), whose design comes first.

## Done when

- For each person, the days of work they have left, by milestone, against when it's due.
- For a team, the same. Work that several teams have is shown under each, and counted once in the total.

## Links

- Requires: [T0004F: Design teams and projects](T0004F-40-design-teams-and-projects.md),
  [T00057: Add teams: their file, and a field on items](T00057-e0-add-teams-their-file-and-a-field-on-items.md)
