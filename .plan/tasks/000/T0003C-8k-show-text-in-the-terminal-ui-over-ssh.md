---
id: T0003C
title: Show text in the terminal UI over SSH
kind: task
status: dropped
parent: T00028
labels: [cli, bug]
---

# T0003C: Show text in the terminal UI over SSH

Over SSH, the UI looks endlessly long: the orange row moves up and down, and there's no text on the screen.

Known so far:

- What hark sends doesn't depend on `TERM`. In a terminal of 40 rows by 120 columns, with `TERM` as each of
  `xterm-256color`, `xterm`, `xterm-ghostty`, and `screen`, and with `COLORTERM` set, the text is sent and stays within
  the 40 rows. So it isn't SSH by itself.
- The row the cursor is on is orange only in full color, which hark uses when `COLORTERM` says so. In 256 colors it's
  gray.
- Where the terminal says that it has no rows and no columns, nothing is drawn at all, which isn't what was seen.

Not known: which terminal it was, what size and colors it reported, and which hark was on the other machine.

## Done when

- What caused it is known, and text shows there.
- A test would have caught it.

## Notes

Dropped on 2026-12-22: It works over SSH from another terminal. Only VS Code's own terminal, over Remote-SSH, showed no text; hark sends the right text at that size and in those colors, so it's how that terminal draws. Turning off its GPU drawing (`terminal.integrated.gpuAcceleration`) brought the text back, and it was still there in a new terminal with that on again: a passing fault there, not in hark.
