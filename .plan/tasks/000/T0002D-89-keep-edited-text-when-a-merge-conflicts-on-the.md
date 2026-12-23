---
id: T0002D
title: Keep edited text when a merge conflicts on the title
kind: task
status: done
parent: T00028
labels: [git, bug]
started: 2026-12-22
finished: 2026-12-22
---

# T0002D: Keep edited text when a merge conflicts on the title

When both sides retitle an item and one of them also changes its first paragraph, hark's merge driver puts that
paragraph inside the heading's conflict, on one side only. Whoever keeps the other side loses the paragraph, with
nothing to say so. `git merge-file` on the same three versions keeps it outside the conflict.

Seen when both sides had also added a paragraph of their own below it.

## Done when

- A paragraph that only one side changed is outside the heading's conflict.
- A test merges that case, and keeping either side keeps the text.
