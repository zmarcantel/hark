---
id: T000A3
title: Show an item's commits without reading every message
kind: task
status: todo
parent: T00092
labels: [bug, core]
---

# T000A3: Show an item's commits without reading every message

`hark show` searches every commit message in history for the item's id. That's 1.5 s on vscode, with 174,000 commits, and 26 s on Linux, with 1.5 million, for each item and each time.

No commit from before the plan can name an item of it. Where the plan began takes git 4 s to find on Linux, and never changes, so it can be kept in the clone.

## Done when

- `hark show` takes under a second on Linux once that's known.
- It finds the same commits as before on both.
