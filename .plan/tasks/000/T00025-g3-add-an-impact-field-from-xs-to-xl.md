---
id: T00025
title: Add an impact field, from XS to XL
kind: task
status: done
parent: T0000A
labels: [feature]
assignees: [zach]
started: 2026-12-22
finished: 2026-12-22
---

# T00025: Add an impact field, from XS to XL

How much an item matters, beside `estimate`, which says what it costs. One of XS, S, M, L, and XL.

## Scope

- The format and its spec, and `check`, which refuses any other value.
- The merge driver, field by field like the rest.
- Filtering: `--where 'impact:>=m'`, and `impact:none` for what nobody has rated.
- Order: what an item requires always comes first. Between two where neither waits for the other, the greater impact
  goes first, then the one with less left of its estimate. None set goes last. A plan with no impacts keeps the order it
  had. `next` puts yours first still, then goes by impact, then by due date.
- Milestones and parents can have one. It isn't passed down to what's under them.
- A command to set it, like `hark estimate`, and the terminal UI's view and edit dialog.
- The skill and the README, which `documents.rs` holds to the commands.

## Out of scope

- Ranking by impact against cost, as one number: worth a task of its own once both are there.
