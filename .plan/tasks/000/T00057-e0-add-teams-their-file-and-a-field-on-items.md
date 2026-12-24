---
id: T00057
title: "Add teams: their file, and a field on items"
kind: task
status: todo
parent: T00050
labels: [feature, core]
requires:
  - T00053
---

# T00057: Add teams: their file, and a field on items

The first part of [the design](T0004F-40-design-teams-and-projects.md): teams, who is in them, and which has what.

## Scope

- `.plan/teams.yml`: each team with its `members`, `leads`, and `was`.
- `teams` on an item, what's under it having the same, and `show` saying where it comes from.
- Checking both. A team that isn't there is an error that doesn't stop the plan being read.
- A warning where nobody that an item is assigned to is in the team it has from above.
- Setting an item's teams from the command line, by one item or a query.

## Done when

- A team renamed with `was` has all its work, and no item's file changes.
- An older hark only warns of `teams`, and works out other dates. That's fine before 1.0, and the release notes say so.

## Links

- Requires: [T00053: Release: v0.3.1](T00053-6w-release-v0-3-1.md)
