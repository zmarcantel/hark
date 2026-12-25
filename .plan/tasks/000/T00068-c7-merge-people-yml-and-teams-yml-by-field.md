---
id: T00068
title: Merge people.yml and teams.yml by field
kind: task
status: done
parent: T00050
labels: [feature, core]
assignees: [zach]
requires:
  - T00057
started: 2026-12-25
finished: 2026-12-25
---

# T00068: Merge people.yml and teams.yml by field

Two people who change `people.yml` or `teams.yml` at once get a conflict, even over different people. Items are merged by field already, and these should be.

## Done when

- Two branches that each add someone, or that change different things about one team, merge with no conflict.

## Links

- Requires: [T00057: Add teams: their file, and a field on items](T00057-e0-add-teams-their-file-and-a-field-on-items.md)
