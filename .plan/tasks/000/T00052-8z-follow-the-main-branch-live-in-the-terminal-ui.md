---
id: T00052
title: Follow the main branch live in the terminal UI
kind: task
status: todo
parent: T000C9
labels: [feature, tui, core]
requires:
  - T000BB
  - T000BC
  - T000C4
  - T000C5
  - T000C6
---

# T00052: Follow the main branch live in the terminal UI

To see what others push as they push it, without pulling into your checkout all the time. This is the terminal UI's
part: the fetching, the settings, and the login are in what it requires.

## Design

- **It follows every recent branch,** not only main, since that's where people start work.
- **The TUI shows your plan as if you'd just rebased on main,** with a mark on what came from there. No file changes.
- **Uncommitted edits go on top.** Where the two conflict, yours is shown, with a warning.
- **It never rebases by itself.** A key for "pull now" can, when asked.
- **It asks the server every 60 seconds** while the terminal has focus, every 5 minutes otherwise, and at once with `R`.
  Less often where the list of branches is large or slow.
- **Several open at once take turns:** one asks, and the rest read its answer.
- **It's off until you turn it on,** in your own settings for the project, as hark fetches nothing today.
- **When the server can't be reached,** what was there stays, with its age.
- **At first it follows branches, by plain git,** which does for GitHub, GitLab, Forgejo, and the like.

It's a convenience and promises nothing: someone can take an item, finish it, and push between two looks.

## To settle

- What editing an item does when main has a newer one than your checkout.
- How the two plans are joined, now that what's fetched is kept apart from the clone. `git merge-tree` was tried only
  within one repository.
- A laptop that sleeps, Windows, and network disks haven't been tried.

## Done when

- With it on, a push shows in the TUI within about a minute, whether to main or to a branch, and no file in the checkout
  changes.
- Two open at once ask the server once.

## Links

- Requires: [T000BB: Set your own settings for one project](T000BB-1p-set-your-own-settings-for-one-project.md),
  [T000BC: Let only people the project knows hold up work](T000BC-27-let-only-people-the-project-knows-hold-up-work.md),
  [T000C4: Name the review server in the project's settings](T000C4-u4-name-the-review-server-in-the-project-s-settings.md),
  [T000C5: Ask for a locked SSH key once](T000C5-9v-ask-for-a-locked-ssh-key-once.md),
  [T000C6: Fetch only the plan, from the branches that moved](T000C6-k9-fetch-only-the-plan-from-the-branches-that-moved.md)
