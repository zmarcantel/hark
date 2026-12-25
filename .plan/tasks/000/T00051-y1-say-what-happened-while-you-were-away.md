---
id: T00051
title: Say what happened while you were away
kind: task
status: done
parent: T00050
labels: [feature, cli]
assignees: [zach]
requires:
  - T0004F
  - T00057
  - T0006D
started: 2026-12-25
finished: 2026-12-25
---

# T00051: Say what happened while you were away

For someone back from time away: what happened, not what's next. `hark since` has all of it, item by item, and `standup` is
about today.

It compares the plan when you left with the plan now, so what was blocked and freed again in between isn't told. In order:

1. **Yours:** what you own or do that changed, and where you were mentioned.
2. **Finished,** milestones first.
3. **Decisions made,** and what each came to.
4. **Blocked now that wasn't,** and what each waits for.
5. **Plans that moved:** due dates, what's newly at risk, and what was added or dropped.

It's for you and your teams, with other teams' work only where it holds yours up, or stopped doing so. It can be narrowed to a
milestone.

## Since when

- From your last commit before your latest break: the last gap of three working days or more. That holds even once you've
  committed on your first morning back.
- It says what it took, like "since December 11, your last commit before a 9-day break". `--since` says otherwise.
- With no break to be found, it asks for a date.

## Up to what

A checkout is out of date after time away. So it reads the main branch as it was last fetched, and says to run `git fetch` if
that was long ago.

## Done when

- `hark catchup` tells all this, from a start that it works out and says.
- What landed on main while you were away is there even if it was committed before you left.
- Narrowed to a milestone, it covers all of its work, whoever has it, and what it requires elsewhere.
- What moved has its old likely date, its new one, and why, with waits that were added, changed, or ended.

## Links

- Requires: [T0004F: Design teams and projects](T0004F-40-design-teams-and-projects.md),
  [T00057: Add teams: their file, and a field on items](T00057-e0-add-teams-their-file-and-a-field-on-items.md),
  [T0006D: Say why a milestone's likely date moved](T0006D-3g-say-why-a-milestone-s-likely-date-moved.md)
