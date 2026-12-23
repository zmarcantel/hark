---
id: T00011
title: Move the terminal UI's keys to its own crate
kind: task
status: dropped
parent: T00010
labels: [chore]
assignees: [zach]
---

# T00011: Move the terminal UI's keys to its own crate

`keys` is in `hark-core`, and nearly all of it is only for `hark-tui`. `hark config --keys` needs the names of the
actions and their usual keys, so those have to stay where the command line can reach them.

## Notes

Dropped on 2026-12-21: hark config --keys needs most of keys too: the bindings in effect, the problems in the settings, and the key names. Only about 60 of its 520 lines are for the terminal UI alone, and hark-core doesn't need crossterm for any of it, so moving them would split one module across two crates for no gain.
