---
id: T0007A
title: See several plans in one view
kind: task
status: todo
parent: T00062
labels: [feature, cli, core]
---

# T0007A: See several plans in one view

Someone who works in several repositories, each with its own plan, has to ask each of them the same question. Nothing shows that one person has the same days in two of them.

## Scope

- **Plans are listed in one's own settings,** by name and path, and not in any project's: `plans: {api: ~/work/api, app: ~/work/app}`.
- **`--all-plans`** on `next`, `mine`, `standup`, `waiting`, and `workload` gives one list, with the plan's name on each line. The JSON has it too.
- **It only reads.** What changes a plan changes one, as now, and is refused with `--all-plans`.
- Ids are shown with their plan's name, as most plans have a T00001.
- A person is the same one in two plans if they share an email.
- A plan that's missing or can't be read is named, and the others are shown.

## Out of scope

- A forecast over several plans: whose work comes first, and what if they differ on working days?
- An item that requires one in another plan. `--link` can point at it.

## Done when

- Tests have two plans with the same ids and one person in both, and one that can't be read.
