---
id: T000C7
title: Follow a project's changes in Gerrit
kind: task
status: todo
parent: T000C9
labels: [feature, core]
requires:
  - T00052
  - T000C4
  - T000C5
  - T000BC
---

# T000C7: Follow a project's changes in Gerrit

In Gerrit every change under review is a ref of its own, and a large project has tens of thousands. They can't be
followed as branches: Google's servers failed the 90-day limit for changes. Gerrit has to be asked which ones matter.

## Design

- **`gerrit query` over SSH,** with the key that git uses there: open changes that touch `.plan/`, as JSON, with owner,
  files, and ref. Gerrit's documentation allows it to anyone with SSH access.
- **The plan's files come by git,** from the refs it names. A query lists files and not what's in them.
- **A change is one commit,** so what it changed is told from its parent.
- **Whose it is comes from the owner's account,** which the server names. It's trusted if that's a username in
  `people.yml`, as last fetched on the project's main branch, in an entry that names the service. Otherwise it's shown
  and stops nothing.

## To settle

- Whether anyone but its owner can upload to a change. If so, whoever uploaded has to be in `people.yml` too.

## Out of scope

- HTTPS with a token, which the traits leave room for.
- `gerrit stream-events`, which tells of changes as they happen and needs a permission from an administrator.

## Notes

- Tried so far: only the same search over HTTPS, on public servers, in 0.3 to 1.2 s. SSH has only been read about.
- hark's hooks and Gerrit's `commit-msg` hook worked together in a local trial. Changes submitted on the server skip
  hark's hooks, so two may have the same id until `hark check` finds them.

## Done when

- It's been used on a real Gerrit server over SSH, and a start in an open change shows in `hark next`.
- A change by someone who isn't in `people.yml` holds up nothing.

## Links

- Requires: [T00052: Follow the main branch live in the terminal UI](T00052-8z-follow-the-main-branch-live-in-the-terminal-ui.md),
  [T000C4: Name the review server in the project's settings](T000C4-u4-name-the-review-server-in-the-project-s-settings.md),
  [T000C5: Ask for a locked SSH key once](T000C5-9v-ask-for-a-locked-ssh-key-once.md),
  [T000BC: Let only people the project knows hold up work](T000BC-27-let-only-people-the-project-knows-hold-up-work.md)
