---
id: T00064
title: Record the plan's format, and migrate older ones
kind: task
status: todo
parent: T00035
labels: [feature, core]
requires: [T0005F]
---

# T00064: Record the plan's format, and migrate older ones

The plan says which format it's in, so that the format can change. It's part of [the design](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md).

## Scope

- `format` in `.plan/config.yml`, checked against a list of formats. One that's newer, or can't be read, stops every command, and says which version is needed. A plan from before v0.4 can be read, and not changed.
- `hark migrate`, which can be run again, covers the archive, and has `--dry-run`. `hark init` writes the newest format.
- What the hooks do with a plan that's too new: a commit that doesn't touch the plan goes through.
- The rules in `CONTRIBUTING.md` and under "Upgrading" in `README.md`, which say that nothing newer may stop v0.3.1.

## Done when

- A plan in a format that's too new says which hark to get.
- After `hark migrate`, no date has moved and `check` passes.

## Links

- Requires: [T0005F: Design what an item can wait for, and the plan's format](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md)
