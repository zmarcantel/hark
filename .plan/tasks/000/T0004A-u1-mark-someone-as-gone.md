---
id: T0004A
title: Mark someone as gone
kind: task
status: done
parent: T00050
labels: [feature, core]
assignees: [zach]
started: 2026-12-25
finished: 2026-12-25
---

# T0004A: Mark someone as gone

Someone who has left can't be removed while finished work names them, and is still suggested for new work.

## Scope

Their last day is in `.plan/people.yml`:

```yaml
sam:
  name: Sam Okoye
  left: 2027-01-29
```

- `hark people edit sam --left 2027-01-29` sets it, as does "Edit a person" in the terminal UI, and `--left none` takes it away.
- Once that day is over, nothing gives them work: not `assign`, `owner`, `new`, or `status --assign`, nor starting something themselves. They aren't suggested for it either.
- What they had stays as it is until someone changes it, and `check` warns of it while it's open.
- Open work that's only theirs is as if nobody had it: in the schedule, in `next` and `standup`, and in searches like `assignee:none`. Whoever starts it has it.
- `assignee:sam` still finds all that was theirs.

A last day that's still to come changes no dates yet: that needs a schedule that knows each person's days, which is [T0005E](T0005E-t5-say-who-is-part-time-or-away.md).

## Done when

- No command gives work to someone who has left, and no date depends on them.
- A mistake in `left` fails `check`, and the plan is still read.
