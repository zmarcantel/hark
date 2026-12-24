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

- Entries with a kind: `item`, and those that this version doesn't know, kept as their exact text.
- Changing one entry without touching the others' lines or comments. Today some commands write the whole list anew, and would lose what isn't an id.
- Merging by entry, and renumbering ids in them.
- Showing an unknown entry safely, and its limits of length.
- `requires` and `blocked` in JSON.
- The first step of `hark migrate`: from ids to entries.
- A plan in v0.4's format, kept as a test for later versions.

## Done when

- An unknown entry comes through every command that changes an item, and a merge, byte for byte.
- An item with one is never ready, and its dates say "can't tell".
- A branch in the old format, merged with no hooks, leaves a plan that can be read, and that `hark migrate` puts right.

## Links

- Requires: [T00064: Record the plan's format, and migrate older ones](T00064-9l-record-the-plan-s-format-and-migrate-older-ones.md)
