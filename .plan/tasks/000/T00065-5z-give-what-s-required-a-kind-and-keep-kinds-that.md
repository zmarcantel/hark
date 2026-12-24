---
id: T00065
title: Give what's required a kind, and keep kinds that aren't known
kind: task
status: todo
parent: T00035
labels: [feature, core]
requires: [T00064]
---

# T00065: Give what's required a kind, and keep kinds that aren't known

`requires` is a list of ids, and nothing else can be put in it. It's the second part of [the design](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md).

## Scope

- Entries with a kind: `item`, and those that aren't known, kept as their exact text.
- The first pinned reader and writer: plain ids, for v0.3's format.
- Changing one entry without touching the others' lines or comments. Today some commands write the whole list anew, and would lose what isn't an id.
- Merging by entry, and renumbering ids in them. `hark since` compares what entries mean, not how they're written.
- What's a mistake, and fails `check` with the plan still read.
- Showing an unknown entry safely, and its limits of length.
- Each wait in JSON, with its kind and the item it comes from.
- Tests: a sample plan kept for each format, v0.3.2 itself in CI against what this version writes, and merges with each side in each shape.

## Done when

- An unknown entry comes through every command that changes an item, and a merge, byte for byte.
- An item with one is never ready, and its dates say "can't tell".
- A branch in the old format, merged with no hooks, leaves a plan that can be read, and that `hark migrate` puts right.

## Links

- Requires: [T00064: Record the plan's format, and migrate older ones](T00064-9l-record-the-plan-s-format-and-migrate-older-ones.md)
