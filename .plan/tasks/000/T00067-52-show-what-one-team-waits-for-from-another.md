---
id: T00067
title: Show what one team waits for from another
kind: task
status: done
parent: T00050
labels: [feature, cli]
assignees: [zach]
requires:
  - T00057
  - T00059
started: 2026-12-25
finished: 2026-12-25
---

# T00067: Show what one team waits for from another

A team can't see what it's waiting for from another, or what others are waiting for from it, without looking through every item. Three of the four groups that [the design of teams](T0004F-40-design-teams-and-projects.md) was put to asked for this.

## Scope

- What a team's work requires that another team has, and the other way round: each with when it's needed by, and when it's likely done.
- The latest first, by how far it is past when it's needed.

## Done when

- One command, given a team, shows both.

## Links

- Requires: [T00057: Add teams: their file, and a field on items](T00057-e0-add-teams-their-file-and-a-field-on-items.md),
  [T00059: Keep a team's work to the team in the schedule](T00059-q3-keep-a-team-s-work-to-the-team-in-the-schedule.md)
