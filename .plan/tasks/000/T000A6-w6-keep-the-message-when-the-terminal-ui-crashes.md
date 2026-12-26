---
id: T000A6
title: Keep the message when the terminal UI crashes
kind: task
status: done
parent: T00092
labels: [bug, tui]
finished: 2026-12-26
---

# T000A6: Keep the message when the terminal UI crashes

If the terminal UI panics, what it says of it is wiped as the screen is given back, so there's nothing to report. From the Rust expert's audit of v0.6.

## Done when

- The message is printed after the terminal is back as it was.
- A test makes it panic, and reads the message.
