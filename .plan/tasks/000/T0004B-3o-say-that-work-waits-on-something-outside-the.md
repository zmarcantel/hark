---
id: T0004B
title: Let work wait for an event, a date, or a hold
kind: task
status: todo
parent: T00035
labels: [feature, core]
requires: [T00065]
---

# T0004B: Let work wait for an event, a date, or a hold

Work that's stuck on a supplier can only be shown by making an item for it, which then reads as the team's own work. Work that's put off still takes people's time in the schedule, and still comes up in `next`. The kinds, and what each does, are in [the design](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md).

It's for what's outside the plan. Waiting for another team is requiring its item.

## Scope

- `event`, `date`, and `hold`: which are ready, which are done, and what they do to dates, from the item and from above it.
- Commands to add one, change its date, and end it. Before adding one that covers what's under it, they say how much that is: "this holds 14 items, 3 in progress".
- An event that's late is shown as what's overdue is.
- The same from the terminal UI.

## Done when

- A project can be paused with one command and resumed with another, with nothing under it changed.
- Work under something that waits for a delivery can be ready, and be finished, before it comes.
- A day that passes never makes an event have happened.
- Nothing on hold takes anyone's time.

## Links

- Requires: [T00065: Give what's required a kind, and keep kinds that aren't known](T00065-5z-give-what-s-required-a-kind-and-keep-kinds-that.md)
