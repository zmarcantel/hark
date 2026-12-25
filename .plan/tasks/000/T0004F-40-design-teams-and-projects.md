---
id: T0004F
title: Design teams and projects
kind: task
status: done
parent: T00050
labels: [planning, core]
finished: 2026-12-23
---

# T0004F: Design teams and projects

A plan can't say which team has what, or show someone only their team's work. In a large company, `standup`, and catching up
after time away, would cover everyone.

It was put to four made-up groups: two project managers, a team of four, 150 people in 18 flat teams, and 600 in some 90
nested ones. That tests the design, and isn't what real users said.

## Design

- **Teams have a file of their own,** `.plan/teams.yml`, which lists them all, with who is in each. So a reorganisation is a
  change to one file, and v0.3.0 ignores it.

  ```yaml
  ux: {leads: [dana]}
  ux.mobile: {members: [sam]}
  ux.mobile.android: {members: [lee, kim]}
  ads: {members: [ana], was: [growth]}
  ```
- **Teams can be nested, by their names:** `ux.mobile.android` is in `ux.mobile`, in `ux`. The whole name is always written.
- **An item has a field, `teams`.** Labels would do in v0.3.0, but a topic such as `web` would become a team by accident, and
  a slip would go unseen. It can have several: whoever is free first does it, and it's counted once.
- **What's under an item has its teams,** unless it has its own. With neither, it has those of whoever it's assigned to.
  Views say where a team came from, and nothing worked out is written down.
- **Members do the work, and leads answer for it.** A lead sees the team's work, and isn't given it by the schedule.
- **Looking down:** `team:ux.mobile` finds all below it too, and `team:=ux.mobile` only its own. In your views you see your
  own level's work, and a count for each level below, or someone at the top would have thousands of rows.
- **Looking up:** a count of what's untaken one level up.
- **What a team has and nobody does** goes to whoever is free first in it, or below it, once their own team's work is done.
  With nobody to do it, that's what's said, and no one is borrowed.
- **`was` keeps a team's old names,** so that renaming or merging teams changes no items, and an old branch still means the
  right one.
- **A wrong team is an error that `check` tells,** and never stops the plan being read.
- **You can change which teams you're shown,** and nobody's dates. A view that it changes says so. It's kept for each clone, since
  another project can have a team of the same name ([T0005B](T0005B-5g-choose-which-teams-you-re-shown.md)).

## Settled

- **A view's own list of teams** would be applied after the one for every view. The first version has none.
- **A project is a milestone.** Nobody had a case for a new kind. What was missing is a milestone's work that sits elsewhere
  ([T0005C](T0005C-2v-count-what-a-milestone-waits-for-elsewhere.md)), and pausing
  ([T0005D](T0005D-28-pause-work.md)).
- **`standup --team` is your teams,** or the one that's named, and `--everyone` is everyone. In a plan with no teams, `--team`
  is still everyone.
- **v0.3.0 refuses the whole plan once an item has `teams`.** So v0.3.1 reads what it doesn't know
  ([T00053](T00053-6w-release-v0-3-1.md)), and goes out first.

## Done when

- The design is agreed, and there's a task for each part of it.
