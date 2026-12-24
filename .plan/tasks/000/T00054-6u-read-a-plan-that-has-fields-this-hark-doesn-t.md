---
id: T00054
title: Read a plan that has fields this hark doesn't know
kind: task
status: done
parent: T00053
labels: [feature, core]
finished: 2026-12-23
---

# T00054: Read a plan that has fields this hark doesn't know

One item with a field that hark doesn't know stops `list`, `next`, and `show` for the whole plan. So does one in `people.yml`. No field can be added without everyone upgrading at once.

## Design

- **A field it doesn't know is a warning,** and the rest is read as if it weren't there.
- **One that's a slip for a field it does know is an error:** one letter added, missing, or changed, two swapped, or only the case different. `asignees` is one. It says which was meant, and `check` exits 1.
- **That error doesn't stop the plan being read.** Only what leaves an item without a meaning does.
- **An unknown value stays an error,** as a `kind` or `status` does: hark can't guess whether such an item is open.
- **What it doesn't know is kept as it was written,** by every edit and merge. The merge of items does that today. `hark people edit` writes a person's whole entry again, and would lose it.

## Done when

- With a made-up field in an item and in `people.yml`, every command works, and none loses it.
- `asignees:` fails `check`, which names `assignees`, and `list` still lists.
- A store kept by v0.3.0 in `.git/hark/` doesn't bring the old error back.
