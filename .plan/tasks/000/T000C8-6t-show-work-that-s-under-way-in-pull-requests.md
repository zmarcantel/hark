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
- **It's trusted only by the accounts that the server names,** and never by a commit's name or email. Whoever opened it
  and whoever owns the fork both have to be in `people.yml`, as last fetched on the project's main branch: the fork's
  owner can push to it after someone else has opened it. A fork that an organization owns isn't trusted at first.
- **The entry has to name the service,** as `github=ana` does. `ana` may be someone else elsewhere.
- **When the server can't be asked, it isn't trusted.** That's so offline with no earlier answer, or without a login.
- Anything that isn't trusted is shown and stops nothing.
- **The guide says that `people.yml` now grants something:** a change to it wants a careful look, and people who leave
  should be taken out, as a username that's given up can be taken by someone else.

## Notes

- Fetching them all isn't the way: kubernetes lists 94,501, and the list alone is 6 MB.

## Done when

- A pull request that claims every item leaves `hark next` as it was, though its commits have the owner's name and email.
- One that a trusted person opened from a stranger's fork does too.

## Links

- Requires: [T00052: Follow the main branch live in the terminal UI](T00052-8z-follow-the-main-branch-live-in-the-terminal-ui.md)
