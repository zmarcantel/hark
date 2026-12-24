---
id: T00064
title: Record the plan's format, and migrate older ones
kind: task
status: dropped
parent: T00035
labels: [feature, core]
requires:
  - T0005F
---

# T00064: Record the plan's format, and migrate older ones

The plan says which format it's in, so that the format can change. It's part of [the design](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md).

## Scope

- `format` in `.plan/config.yml`, checked against a list of formats. A plan with none is in v0.3's, and `hark init` writes the newest.
- What each thing needs: a kind, a key, a field, a setting, or a file that isn't safe to ignore says which format it came with. Every change and `check` compare that with the plan's.
- `hark migrate`, which skips what's right already, rereads what it wrote, can be run again, covers the archive, and has `--dry-run` and `--to`. It says what to upgrade first.
- The rules in `CONTRIBUTING.md` and under "Upgrading" in `README.md`: what's safe to ignore, when the format is raised, and that a shape that changes has its old reader and writer pinned.

## Done when

- A plan in v0.3's format can be read and changed as before, and is refused only what that format can't hold.
- After `hark migrate`, no date has moved and `check` passes. Run again, it changes nothing.

## Notes

Dropped on 2026-12-24: A list that takes either shape needs no format for each version, and no migrating. Before 1.0 the format may break, and the release notes say how.

## Links

- Requires: [T0005F: Design what an item can wait for, and the plan's format](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md)
