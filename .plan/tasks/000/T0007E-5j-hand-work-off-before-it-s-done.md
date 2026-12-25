---
id: T0007E
title: Hand work off before it's done
kind: task
status: todo
parent: T00073
labels: [feature, core, cli]
requires:
  - T0007B
---

# T0007E: Hand work off before it's done

There's nothing between in progress and done for work that whoever did it has finished with, but that has to stay in sight: it's being reviewed, tested, deployed, or confirmed by a customer. Which of those it is differs from team to team, so there's one status for them all, and label groups for the rest.

## Scope

- **`status: handed-off`,** after `in-progress` and before `done`. Nothing else is added to the file.
- **`hark status handed-off T00001`,** with `--assign` or `--teams` for who has it now, or else it stays whose it is. With `--teams`, and no `--assign`, its assignees are cleared.
- **Whoever hands it to someone else becomes a watcher.**
- **Nothing is left of its estimate,** unless `--remaining` says what the check will take, which is then the time of whoever has it.
- **It isn't done:** what requires it waits, what it's in can't be finished, and it can be overdue. A milestone says how many are handed off, apart from those that are done.
- **`next`, `mine`, `standup`, and the terminal UI** have it in a section of its own, and first for whoever has it.
- **For how long is worked out from git,** as it is for waits, and not written down. It's stale by the same setting as other work.
- **Forecasts** say that a date doesn't allow for the check, unless it waits for something with an expected day or has work left.
- **It's finished** by `done`, `Fixes:`, or `Verified:`. If the check fails, `hark status in-progress` takes it back, and asks for what's left. A trailer hands it off, and `Fixes:` still means done.
- Tasks only, and not while anything under it is still to do.
- **On a branch** it's read as other statuses there are, so main can say who has it before it's merged.
- **The guide has stages by label group,** such as `in-review` and `not-deployed`, along with it.
- The change to the format is shown before it's made, and the release notes say that everyone who shares a plan has to have 0.6 before one of them uses it: an older hark can't read the plan at all.
- **A status that hark doesn't know** says that a newer one may, so that the next one is easier.

## Out of scope

- Statuses of a project's own.

## Done when

- Tests take one through each way in and out, by command and by trailer, to a person, to a team, and to nobody.
- Tests have a milestone, a forecast, and a merge with one in them.

## Links

- Requires: [T0007B: Mean one thing by started and ready](T0007B-5c-mean-one-thing-by-started-and-ready.md)
