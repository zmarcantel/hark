---
id: T000AA
title: Test that each command changes only its own lines
kind: task
status: done
parent: T00092
labels: [test, core]
finished: 2026-12-26
---

# T000AA: Test that each command changes only its own lines

hark says that a change touches only the lines it must. Run every command that writes on a plan with odd spacing, comments, and unknown fields, and compare all the files.

## Done when

- Each command that writes is tried, from a list that the program gives, so a new one can't be left out.
- Any other line that changes fails the test.
