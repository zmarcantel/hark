---
id: T00012
title: Make the closed-terminal test wait for the screen, not the clock
kind: task
status: done
parent: T00010
labels: [tests]
assignees: [zach]
finished: 2026-12-21
---

# T00012: Make the closed-terminal test wait for the screen, not the clock

`the_screen_ends_with_its_terminal` waits a second and a half and takes it that the screen is up. Under `script` nothing
answers when the program asks where the cursor is, so it may not be. The test after it in `stuck.rs` answers, and shows
how.
