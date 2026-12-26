---
id: T00080
title: Show a team with all the teams in it
kind: task
status: todo
parent: T0007F
labels: [feature, cli, tui]
---

# T00080: Show a team with all the teams in it

`--team trust` shows what Trust has itself, and only a count for the teams a level down. When the work is all in teams further down, whoever leads Trust sees "nothing".

## Scope

- **A way to ask for a team and all that's in it,** however deep, for `standup`, `waiting`, and `workload`. Without it, they show what they do now.
- **`standup`** has what's in progress, blocked, and late, by team.
- **`waiting`** has what they wait for from outside of them all, and who waits for them. Waits between teams that are both in it are left out.
- **`workload`** has each team's total, and which milestones will be late.
- It stays readable with 20 teams.
- The terminal UI's choice of teams, and the JSON, have it too.

## Notes

What it's called is open: `--deep`, `--recurse`, and `--tree` are some choices. `--below` was turned down.

## Done when

- The name has been chosen.
- Tests have teams three deep, with work only at the bottom, and a wait between two of them.
