---
id: T000C8
title: Show work that's under way in pull requests from forks
kind: task
status: todo
parent: T00062
labels: [feature, core]
requires:
  - T00052
---

# T000C8: Show work that's under way in pull requests from forks

Work in a fork isn't on any branch of the project's own repository, so following its branches doesn't show it.

## Scope

- Open pull requests from forks that touch `.plan/`, asked for with the login that `gh` has.
- One holds up work only if the account that the server names matches a username in main's `people.yml`. Anyone else's
  is shown and stops nothing: otherwise a stranger could claim every item.

## Notes

- Fetching them all isn't the way: kubernetes lists 94,501, and the list alone is 6 MB.

## Done when

- A pull request that claims every item leaves `hark next` as it was.

## Links

- Requires: [T00052: Follow the main branch live in the terminal UI](T00052-8z-follow-the-main-branch-live-in-the-terminal-ui.md)
