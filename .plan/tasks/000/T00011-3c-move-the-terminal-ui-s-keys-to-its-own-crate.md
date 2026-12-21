---
id: T00011
title: Move the terminal UI's keys to its own crate
kind: task
status: todo
parent: T00010
assignees: [zach]
---

# T00011: Move the terminal UI's keys to its own crate

`keys` is in `hark-core`, and nearly all of it is only for `hark-tui`. `hark config --keys` needs the names of the
actions and their usual keys, so those have to stay where the command line can reach them.
