---
id: T0006A
title: Tell which item a requirement means by its id, not its line
kind: task
status: done
parent: T00060
labels: [bug, core]
finished: 2026-12-24
---

# T0006A: Tell which item a requirement means by its id, not its line

When two branches made the same id and one item gets a new one, each reference has to be told apart: which of the two did it mean? In a list written over several lines, that goes by whether a side had exactly the same line. So a line that was changed since the branches parted, if only by a comment, is taken for the other item. Nothing says so.

`- T00001` was there before the branches parted. Someone adds a comment to it, and another branch makes a T00001 of its own. After renumbering, the reference points to the new item.

## Done when

- A reference in the front matter is told apart by its field and its id, however its line is written.
- One that can't be told apart is said, as in prose.
