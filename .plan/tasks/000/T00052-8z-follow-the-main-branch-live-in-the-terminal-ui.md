---
id: T00052
title: Follow the main branch live in the terminal UI
kind: task
status: todo
parent: T00062
labels: [feature, tui, core]
---

# T00052: Follow the main branch live in the terminal UI

To see what others push as they push it, without pulling into your checkout all the time.

## Design

- **The TUI shows your plan as if you'd just rebased on main,** with a mark on what came from there. `git merge-tree` makes the
  merge with no file changed: tried on a small plan, it kept both sides' labels, took main's status, and left the checkout and
  an uncommitted edit alone. No second worktree is needed, as hark can read a plan from git's objects.
- **Uncommitted edits go on top.** Where the two conflict, yours is shown, with a warning.
- **It never rebases by itself.** A key for "pull now" can, when asked.
- **It asks git every 30 to 60 seconds** whether main moved, with `git ls-remote`: 0.3 seconds, on any host, with the login
  that's there. No host tells a laptop of a push. GitHub's `gh event listen` is only for pull requests, and webhooks need a
  server with a public address.
- **Work begun on a branch that's pushed** shows up too.
- **It's off until you turn it on,** as hark fetches nothing today.
- **What it fetches is kept apart from `origin/main`.** Moving that unasked makes `git push --force-with-lease` less safe.
- **It never waits for a password.** With an SSH key that's locked, `ssh-add` asks once in the terminal, for an agent that hark
  starts and that ends with it. hark never sees the password.

## To settle

- Keys that want a touch or an approval each time: one SSH connection kept open may do, and has to be tried.
- What editing an item does when main has a newer one than your checkout.

## Done when

- With it on, a push to main shows in the TUI within a minute, and no file in the checkout changes.
- A locked key is asked for once, and never in the background.
