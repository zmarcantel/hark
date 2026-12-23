---
id: T00038
title: Assign an item to whoever starts it
kind: task
status: done
parent: T00028
labels: [feature]
started: 2026-12-22
finished: 2026-12-22
---

# T00038: Assign an item to whoever starts it

Work that someone starts without being assigned to it isn't theirs: `hark mine`, `hark standup`, and For me leave it out.
`hark branch` already assigns whoever runs it. Every way of starting an item should.

- **Only if it's assigned to nobody.** Otherwise, who has it stays as it was.
- **In the terminal UI,** choosing a status is one form: the statuses, and under them who it's assigned to, which counts
  when in progress is chosen. Left alone it's you, or whoever has it. Enter is still all it takes.
- **On the command line,** `hark status in-progress` does the same, with `--assign` for someone else and `--no-claim` for
  nobody, as `hark branch` has.
- **`Starts:`** assigns the commit's author.
- If hark doesn't know who you are, it's started, assigned to nobody, and says so.

## Done when

- Each of these does it, with a test.
- The skill and the guide say so.
