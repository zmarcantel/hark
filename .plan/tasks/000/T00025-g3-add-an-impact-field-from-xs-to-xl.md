---
id: T00025
title: Add an impact field, from XS to XL
kind: task
status: todo
parent: T0000A
labels: [feature]
assignees: [zach]
---

# T00025: Add an impact field, from XS to XL

How much an item matters, beside `estimate`, which says what it costs. One of XS, S, M, L, and XL.

## Scope

- The format and its spec, and `check`, which refuses any other value.
- The merge driver, field by field like the rest.
- Sorting and filtering: `--where impact:>=m`, and `list` and `next` ordered by it.
- A command to set it, like `hark estimate`, and the terminal UI's view and edit dialog.
- The skill and the README, which `documents.rs` holds to the commands.

## Out of scope

- Ranking by impact against cost in `next`: worth a task of its own once both are there.
