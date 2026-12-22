---
id: T00026
title: Let the config group labels, one label from each group
kind: task
status: done
parent: T0000A
labels: [feature]
assignees: [zach]
finished: 2026-12-21
---

# T00026: Let the config group labels, one label from each group

Labels already say what sort of work an item is (`bug`, `feature`), but nothing keeps an item to one of them. A group in
`config.yml` names a closed set, such as `type: [bug, feature, chore]`, and an item has at most one label from it. A
group can be marked required, so every item has one.

## Scope

- The groups in `config.yml`, each with its labels and whether it's required.
- `check`: two labels from one group, or none from a required group, is an error.
- The terminal UI's creation and edit dialogs: one choice per group, in the config's order, with none first unless the
  group is required. The free labels field stays for labels in no group.
- `--where` by group, as in `type:bug`.
- The skill and the README.

## Out of scope

- A field of its own for the type of work: a required group does that job.
