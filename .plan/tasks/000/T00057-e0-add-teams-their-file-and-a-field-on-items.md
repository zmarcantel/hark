---
id: T00057
title: "Add teams: their file, and a field on items"
kind: task
status: done
parent: T00050
labels: [feature, core]
assignees: [zach]
requires:
  - T00053
started: 2026-12-25
finished: 2026-12-25
---

# T00057: Add teams: their file, and a field on items

The first part of [the design](T0004F-40-design-teams-and-projects.md): teams, who is in them, and which has what.

## Scope

- `.plan/teams.yml`: each team with its `members`, `leads`, and `was`.
- `teams` on an item, what's under it having the same, and `show` saying where it comes from.
- Checking both. A team that isn't there is an error that doesn't stop the plan being read.
- A warning where nobody that an item is assigned to is in the team it has from above.
- Setting an item's teams from the command line, by one item or a query: `hark assign --teams ads T00004`, with `add`, `remove`, and `none` as for people.
- Changing `teams.yml` from the command line, as `hark people` does `people.yml`:

  ```
  hark teams
  hark teams add ux.mobile --member lee,kim --lead dana
  hark teams edit ux.mobile --add-member sam --remove-member kim
  hark teams edit ux --rename design
  hark teams remove growth --into ads
  ```

  A rename takes the teams below along, and it and `--into` keep the old name in `was`. Removing a team is refused while an item or a team below needs it.

## Done when

- A team renamed with `was` has all its work, and no item's file changes.
- An older hark only warns of `teams`, and works out other dates. That's fine before 1.0, and the release notes say so.
- A team added with members and leads leaves the same `teams.yml`, byte for byte, as one added with none and then edited to add them, whether in one edit or one for each. A test holds them to it. Only what's refused differs: `add` for a team that's there, and `edit` for one that isn't.
- Adding someone who's in the team already changes nothing.

## Links

- Requires: [T00053: Release: v0.3.1](T00053-6w-release-v0-3-1.md)
