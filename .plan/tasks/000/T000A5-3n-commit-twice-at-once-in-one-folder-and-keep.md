---
id: T000A5
title: Commit twice at once in one folder and keep both right
kind: task
status: todo
parent: T00092
labels: [bug, core]
---

# T000A5: Commit twice at once in one folder and keep both right

Two commits made at the same time in one working tree, as coding agents may make, can each run hark's hooks while the other's are at work. From the git expert's audit of v0.6.

## Done when

- What goes wrong is reproduced and written down here.
- Each commit has the changes that its own trailers ask for and no others, or is refused with the reason.
- A test makes two at once, many times over.
