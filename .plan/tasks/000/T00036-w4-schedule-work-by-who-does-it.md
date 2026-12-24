---
id: T00036
title: Schedule work by who does it
kind: task
status: done
parent: T00053
labels: [core, tui, feature]
finished: 2026-12-23
---

# T00036: Schedule work by who does it

The Gantt chart shares work out among a number of workers, and takes no notice of who it's assigned to. It can put three
jobs of one person's side by side, and so promise a date that they can't make. Moving work from someone who has too much
to someone who has nothing leaves the finish where it was.

## Design

- **Assigned work waits for whoever has it.** Nobody does two things at once.
- **Work that nobody has goes to whoever is free first.** That can be someone with work of their own, and then they're busy.
  Of several who are free, it goes to the one with the least left to do.
- **Work that several people have goes to whichever of them is free first.** It takes as long as its estimate says, and
  only one of them is busy with it. An estimate is an amount of work, so having both do all of it would count it twice, and
  splitting it evenly would be too hopeful. When it matters who does what, each gets a task of their own under it.
- **A decision takes its owner's time**, unless it's assigned to someone. Owning a task doesn't: that's answering for it,
  not doing it.
- **`gantt.workers` is how many people there are.** Unless it's set, it's `assigned`: as many as have open work assigned to
  them, or one if nobody has. A number above that adds people who have nothing yet. A number below it is still the most
  things done at once.
- **`all` still means as many as the work allows**, except that nobody does two things at once.
- A plan with nobody assigned, and the same number of workers, keeps its dates.

Teams and time away can come later, without changing any of this.

## Done when

- The chart never has one person doing more at once than they can.
- What's at risk, and the standup's likely dates, follow from the same schedule.
