---
id: T000B0
title: Test unusual uses of the 0.6 commands
kind: task
status: done
parent: T00092
labels: [test, core]
finished: 2026-12-26
---

# T000B0: Test unusual uses of the 0.6 commands

The testing expert put these faults in by hand, and no test noticed. The code was right. See first which still get through.

- Handing off: a day in the future, a finished date left on, someone who has left made a watcher.
- `catchup --mine`: "next" offers other people's items.
- `check --commits`: `Hands-off:` accepted whatever the status is, archived items said to be missing, dropped ones said to be unfinished.
- A branch named `0.6` chosen over the version.
- Reports: a logo that's too large, and a CSV cell that a spreadsheet would run as a formula.

## Done when

- Each has a test that fails with the fault in.
