---
id: T00037
title: Order what's ready by what it unlocks
kind: task
status: done
parent: T00028
labels: [core, feature]
started: 2026-12-22
finished: 2026-12-22
---

# T00037: Order what's ready by what it unlocks

What's ready is sorted by impact, and an item without one comes last. So a minor later item, marked S, was offered above
an unrated one that most of the plan was waiting for. Requirements decide what is on the list, but not where.

An item's **gravity** says how much it matters by itself and by what it unlocks: all that waits for it, directly or
further along.

- Each impact has a mass, double the one below: XS 1, S 2, M 4, L 8, and XL 16.
- Its gravity is the greatest mass among itself and what waits for it, then half of the next greatest, a quarter of the
  one after, and so on.

So one big thing gives all of its weight, and many small ones add up to only a little. As masses double and what's added
halves, a pile of smaller items comes near the next size up and never reaches it: a hundred S are less than one M.

What's ready is then in this order, each step settling only what those before it leave tied:

1. Yours.
2. Items whose milestone isn't itself waiting for another. The rest can still be started, and are marked as early.
3. Pieces of something that's already in progress.
4. The greatest gravity.
5. The soonest due.
6. The least work left.

No impact counts as M, wherever impact is used to sort: L and XL are above it, and S and XS below. The item itself still
shows none.

A bare number would only make people ask where it came from, so it isn't shown in a row. Where an item is placed by
something that waits for it, its row says so, as `unlocks T00012 (XL)`.

## Done when

- `hark next`, Now, and a standup's "Up next" have this order.
- `hark next --help` and the skill say what the order is.
- Tests cover each step, an impact that comes from further along, and that no pile of smaller items outweighs a bigger
  one.
