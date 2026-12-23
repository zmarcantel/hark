---
id: T00036
title: Schedule work by who does it
kind: task
status: todo
parent: T00035
labels: [core, tui, feature]
---

# T00036: Schedule work by who does it

The Gantt chart shares work out among a number of workers, and takes no notice of who it's assigned to. It can put three
jobs of one person's side by side, and so promise a date that they can't make. Moving work from someone who has too much
to someone who has nothing leaves the finish where it was.

This needs a design before it's built.

## To settle

- What becomes of work that's assigned to nobody, or to several people.
- What `gantt.workers` means once people count.
- Whether teams count, as the workers are one pool for the whole plan.
- Whether time away belongs in it. There's nowhere to record a holiday now.

## Done when

- The design is agreed.
- The chart never has one person doing more at once than they can.
- What's at risk follows from the same schedule.
