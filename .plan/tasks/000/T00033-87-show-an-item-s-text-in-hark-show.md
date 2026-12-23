---
id: T00033
title: Show an item's text in `hark show`
kind: task
status: done
parent: T00028
labels: [cli, feature]
started: 2026-12-22
finished: 2026-12-22
---

# T00033: Show an item's text in `hark show`

`hark show` gives an item's state and what it's related to, but not what it says, nor a hint that it says anything. The
text is where one person or agent leaves word for the next. Without it, the only ways to it are the terminal UI, the
file, and `--fields id,body`, which prints it as one line of JSON.

Three of the four people who tried hark on real work ran into this.

## Done when

- `hark show ID` prints the text, or says how to see it.
- The skill and the README say the same.
