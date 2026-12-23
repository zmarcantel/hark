---
id: T00042
title: Go to the item whose id was typed
kind: task
status: done
parent: T00028
labels: [bug, tui]
assignees: [zach]
impact: S
started: 2026-12-23
finished: 2026-12-23
---

# T00042: Go to the item whose id was typed

With `:`, an id that's all letters, such as `a` for T0000A, comes after every item that has the letter in it, and is out of sight below them. Enter opens another item.

## Done when

- `:`, an item's short id, and enter open that item, with a test.
