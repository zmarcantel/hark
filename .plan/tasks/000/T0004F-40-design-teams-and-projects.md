---
id: T0004F
title: Design teams and projects
kind: task
status: todo
parent: T00035
labels: [planning, core]
---

# T0004F: Design teams and projects

A plan can't say which team has what, or show someone only their team's work. In a large company, `standup`, and catching up
after time away, would cover everyone. A project is close to a milestone in what it holds, but may be shown and worked out
differently.

## Leaning towards

- **Teams are nested paths:** `ux.mobile.android` is a team in `ux.mobile`, in `ux`. The tree is listed in the config, so that
  a typo isn't a new team.
- **`people.yml` lists each person's teams,** at any depth.
- **An item's team is a label,** from a group with a meaning of its own. What's under an item has its team, unless it has one
  itself.
- **Looking down:** `team:ux.mobile` finds everything in it too, and someone on it sees all of that in their views.
- **Looking up:** someone on android sees android's, not all of ux's. Work that's only `ux.mobile`'s can still go to them.
- **Your own config can add teams to what you're shown, or take them away,** for each view. It changes only what you see, not
  who work is scheduled for.
- **Work that a team has and nobody in it does** goes to whoever on the team is free first.

## To settle

- Whether an item can have several teams. Several people can have one, so the same rules could do: whoever is free first, and
  the work counted once, in equal shares.
- What a project is: a milestone, a milestone shown differently, or something of its own. A team lasts, and a project ends and
  can take several teams.
- What `standup --team` means, which is everyone today.
- What 0.3.0 does with it. It takes such labels, but refuses the whole plan once `people.yml` or the config has teams.

## Done when

- The design is agreed, and there's a task for each part of it.
