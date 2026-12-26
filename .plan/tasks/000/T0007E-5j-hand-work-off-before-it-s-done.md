---
id: T0007E
title: Hand work off before it's done
kind: task
status: done
parent: T00073
labels: [feature, core, cli]
assignees: [zach]
requires:
  - T0007B
started: 2026-12-25
finished: 2026-12-25
---

# T0007E: Hand work off before it's done

There's nothing between in progress and done for work that whoever did it has finished with, but that has to stay in sight: it's being reviewed, tested, or confirmed. Which of those it is differs from team to team, so there's one status for them all, and label groups for the rest.

**Handed off: the last person has finished their part, and whoever has it now hasn't started theirs.** Once they start, it's in progress again. An item can go back and forth between the two as often as a review takes.

## Scope

- **`status: handed-off`.** Nothing else is added to the front matter.
- **`hark status handed-off T00001 --assign omar`.** The assignees are then exactly those who are named, and those who were there before are added to the watchers, unless they're named again.
- **Somebody has to be named.** Work that's nobody's is forgotten. What waits for a deploy is handed to whoever will see that it worked, which may be `me`, and can wait for an event with a day.
- **A team can be an assignee,** as in `--assign qa`, which is an error now, and its members see it as theirs to take. An item's `teams` stay as they are, as they say whose work it is. A team and a person can't have the same name.
- **`## Handoffs`,** a section of the item's text, gets a line for each: the day, from whom, to whom, and with `--why`, the reason: `- 2026-12-19  carla → uma: breaks on Safari`. hark shows them, and never counts them.
- **For how long it has waited** is from the last of those lines, or, if that can't be read, from git, as "at least".
- **Its estimate stays as it is,** and what's left is what it says, as the next one's work. hark can't know how much that is: whoever hands it off says so with `--remaining`, or whoever has it now sets it. The command says how much is left. The first `started` stays.
- **It isn't done:** what requires it waits, what it's in can't be finished, and it can be overdue. A milestone says how many are handed off, apart from those that are done.
- **`next`, `mine`, `standup`, and the terminal UI** have what's handed to you first, in a section of its own.
- **Forecasts** say that a date doesn't allow for the check, nor for more rounds of it.
- **It's finished** by `done`, `Fixes:`, or `Verified:`, without having to be started. `in-progress`, or `Starts:`, takes it up. A trailer hands it off too, and `Fixes:` still means done.
- Tasks only, and not while anything under it is still to do.
- **Merges:** two branches that hand it to different people are a conflict. Now, both are assigned.
- **On a branch** it's read as other statuses there are, so main can say who has it before it's merged.
- **The guide says** that a review is one item, however often it goes back and forth, and that pieces that would each have an estimate are several. hark doesn't suggest it. It has stages by label group too, such as `in-review`.
- The change to the format is shown before it's made. It's still schema `v0`, so nothing is written of a version, and the release notes say that everyone who shares a plan has to have 0.6 before one of them uses it: an older hark can't read the plan at all.
- **A status that hark doesn't know** says that a newer one may, so that the next one is easier.

## Out of scope

- Statuses of a project's own.

## Done when

- Tests take one from one to the next and back, to a person, to a team, and to oneself, by command and by trailer, and finish it from there. With nobody named it's refused.
- Tests have a milestone, a forecast, a merge of two that differ, and a line of the section that someone has changed.

## Notes

For the release notes:

- **Everyone who shares a plan needs 0.6 before one of them hands anything off.** An older hark can't read a plan with `handed-off` in it at all.
- `status` can be `handed-off`, `assignees` can name a team, and `## Handoffs` is a section that hark writes to. A person and a team with the same name are now a mistake that `check` tells of.
- `hark status handed-off T00001 --assign uma --why "..." --remaining 2h`, and the trailer `Hands-off: T00001 uma`. A plan that sets `trailers` itself has to add `hands-off: handed-off`.
- JSON: `handed_to_you` in `next` and `standup`, `handed_off` in `forecast` and in `elsewhere`, `handed_on_branch` on an item, and `handed-off` as a change in `since`.

A branch's hand-off shows on main before it's merged, in `next` too, as that's when a review is. Taking a `Hands-off:` trailer out of a commit by amending it changes nothing back, and says so.

## Links

- Requires: [T0007B: Mean one thing by started and ready](T0007B-5c-mean-one-thing-by-started-and-ready.md)
