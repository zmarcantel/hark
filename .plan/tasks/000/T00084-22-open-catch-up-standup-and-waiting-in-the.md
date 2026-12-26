---
id: T00084
title: Open catch-up, standup, and waiting in the terminal UI
kind: task
status: todo
parent: T0007F
labels: [feature, tui]
requires:
  - T0007E
  - T00077
  - T00083
---

# T00084: Open catch-up, standup, and waiting in the terminal UI

`hark catchup`, `hark standup`, and `hark waiting` are only on the command line. A tab for each would make eleven.

## Scope

- **A tab is for what's looked at all day, and a page for what's looked at now and then.** Waiting is a tab, at 5. Catch-up and Standup are pages, and so are Stack and Coverage, which were tabs at 5 and 8. The others keep their numbers: For me, Now, Outline, Browse, Waiting, Gantt, Decisions.
- **`g` opens a list of the pages, each with a letter:** `gc` is Catch-up, `gs` Standup, `gk` Stack, and `gv` Coverage. Typed quickly, the list needn't be seen. `g` can be changed, as other keys can.
- ctrl+p finds the pages by name too, among its commands.
- On a page, an item can be chosen and opened, and escape goes back.
- They show what the commands do, by the same code, with handoffs, `--mine`, and the record of waits. A team that's chosen with `T` holds on them too.
- **`tui.opening_team`** is a setting of one's own: `mine`, or a team, for `T` to be on from the start. `tui.opening_tab` is only for the tab.
- `stack` and `coverage` still work in `tui.opening_tab`, and `tab-stack` and `tab-coverage` as keys that someone has set.

## Done when

- Tests open each page by its letters and by its name, and an item from it.
- The guide has the pages, and `just guide` writes their keys.

## Links

- Requires: [T0007E: Hand work off before it's done](T0007E-5j-hand-work-off-before-it-s-done.md),
  [T00077: Say where you were in catchup, with --mine](T00077-37-say-where-you-were-in-catchup-with-mine.md),
  [T00083: Keep a record of what was waited for](T00083-1f-keep-a-record-of-what-was-waited-for.md)
