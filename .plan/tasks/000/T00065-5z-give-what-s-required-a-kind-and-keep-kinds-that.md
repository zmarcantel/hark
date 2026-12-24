---
id: T00065
title: Let an entry of requires be a mapping, beside plain ids
kind: task
status: done
parent: T00035
labels: [feature, core]
assignees: [zach]
started: 2026-12-24
finished: 2026-12-24
---

# T00065: Let an entry of requires be a mapping, beside plain ids

`requires` is a list of ids, and nothing else can be put in it. This lets an entry be a mapping too, as [the design](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md) says. What events and holds do comes after it.

## Scope

- An entry is an id, or a mapping with one key, its kind. Both can be in one list. Either has lines of its own, with nothing in braces, and what's written otherwise is put so when it's read.
- Changing one entry without touching the others' lines or comments. Today some commands write the whole list anew, and would lose what isn't an id.
- Merging by entry, and renumbering ids beside entries that aren't. `hark since` compares what entries mean, not how they're written.
- What's a mistake, and fails `check` with the plan still read: the item waits, and its text is kept.
- Showing an unknown entry safely, and its limits of length.
- Each wait in JSON, with its kind and the item it comes from.
- What a field holds in v0, in `CONTRIBUTING.md` and format.md: any of its shapes, told by what's written.

## Out of scope

- Older versions reading what this one writes. The release notes say how the field changed.

## Done when

- An entry that isn't an id comes through every command that changes an item, and a merge, with its values and comments as they were.
- An item with one that isn't known is never ready, and has no likely date.
- Reading a plan changes no more of a file than how its `requires` is laid out, and says so.
