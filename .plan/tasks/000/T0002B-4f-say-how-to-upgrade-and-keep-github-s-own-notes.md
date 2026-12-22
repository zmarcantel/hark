---
id: T0002B
title: Say how to upgrade, and keep GitHub's own notes off a release
kind: task
status: done
parent: T00028
labels: [docs]
assignees: [zach]
finished: 2026-12-22
---

# T0002B: Say how to upgrade, and keep GitHub's own notes off a release

Two things that releasing v0.2.0 showed were missing.

## Scope

- The README says how to upgrade the command, the hooks, and the skill, that none of them does it by itself, and how to
  have Claude Code do it for the skill.
- A release's page on GitHub has our notes and a link to all that changed, without GitHub's own notes under them. Those
  are made from pull requests, so v0.2.0's listed only the bot's.

## Done when

- The README has a section on upgrading.
- The release workflow writes the link itself.
