---
id: T00088
title: Draw a report as one sheet, the newest and weightiest first
kind: task
status: done
parent: T00073
labels: [feature, cli]
assignees: [zach]
started: 2026-12-25
finished: 2026-12-25
---

# T00088: Draw a report as one sheet, the newest and weightiest first

Make the report's page one that a client, a sponsor, or a team lead can read in a minute. Zach chose the single sheet
of three layouts, and a summit of two project managers, two team leads, and two UI engineers reviewed it three times.

## Scope

- A sentence at the top on what's overdue or likely to be late, then what was finished and what's to be decided.
- One fact in each column of the table, and no column that nobody needs.
- Decisions, waits, and work in progress before what's finished.
- Milestones inside others: right after the outer one, indented, and counted in what it says is done.
- `--sort-milestones newest|late|plan` and `--sort-items impact|newest|plan`.
- Readable on a phone, on paper, in the dark, and by a screen reader.

## Out of scope

- A project's own title, logo, colours, and template: T00075.
- A setting for the order, and a limit to how deep milestones are shown.

## Done when

Zach has seen hark's own report and is happy with it.

## Notes

- Milestones inside others are all shown and all counted, as a hidden one could be the one that's late.
- "Sooner" stays quiet, not green: beside a red "47 days after" it would say two things at once.
- The newest work leads, even over what's late: the sentence at the top has the risk.
