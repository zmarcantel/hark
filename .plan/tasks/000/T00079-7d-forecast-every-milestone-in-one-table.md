---
id: T00079
title: Forecast every milestone in one table
kind: task
status: todo
parent: T00073
labels: [feature, cli]
---

# T00079: Forecast every milestone in one table

`hark forecast` takes one item, so what a change does to every date has to be asked once for each milestone.

## Scope

- **`hark forecast` with no item** is a table of the open milestones, each with its due date and its likely one, and those that will be late marked. It's an error now.
- **With `--since`,** the likely date then and now, and how far it moved.
- **`--until`,** as `hark since` has it, so that a branch can be compared with main without switching to it. With an item too.
- The JSON has the same.
- The report has these dates for its milestones, so both take them from the same code.
- The guide says how to ask "what if": make the change, look, and keep it or undo it with git.

## Out of scope

- A way to say a change without making it.
- What moved each date: `hark forecast T00001` says so.

## Done when

- Tests have a plan with several milestones, with `--since`, and with `--until` a branch that isn't checked out.
- The report and the table give the same dates.
