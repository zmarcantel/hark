---
id: T0002A
title: Write a guide to using hark
kind: task
status: done
parent: T0000A
labels: [docs]
requires:
  - T00025
started: 2026-12-22
finished: 2026-12-22
---

# T0002A: Write a guide to using hark

People ask whether hark can do what it already does: the README is where they look, and it can't hold everything and
still be read. It should say what hark is and get someone started; a guide should answer "can it do this?".

## Scope

Short pages in `docs/guide/`, linked from the README:

- **Settings:** each one, what it does, the values it takes, its default, whether it's yours or the project's, and an
  example.
- **Keys:** each one, by screen, and how to change them.
- **The body editor:** its three choices, and the table of vim's keys, from the README.
- **Git:** the hooks, trailers, merging without the hooks, and CI, from the README.

The README keeps a line on each, with a link, such as that there's a mode with vim's keys.

The tables of settings and keys are made from what the program itself says of them, and a test fails when they no longer
match.

## Out of scope

- How the terminal UI should look and work, for those who change it: that has its own task.

## Done when

- Every setting and key is in the guide, the impact field too, and a new one that isn't fails a test.
- The README has no table of keys or settings, and nothing it said is lost.

## Links

- Requires: [T00025: Add an impact field, from XS to XL](T00025-g3-add-an-impact-field-from-xs-to-xl.md)
