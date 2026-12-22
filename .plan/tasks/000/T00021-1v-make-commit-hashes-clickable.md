---
id: T00021
title: Make commit hashes clickable
kind: task
status: done
parent: T0000A
labels: [tui, git, feature]
started: 2026-12-22
finished: 2026-12-22
---

# T00021: Make commit hashes clickable

When the TUI references a commit hash in activity, there should be a way to view that commit.
We can simply reach out to `git` for the commit's message, author, etc. and display it.
The more involved feature would be to do that but also cross-link everything the commit touches so you could task -> commit -> task -> task -> commit and so on.

## Scope

- **A commit's own screen:** its message, who made it and when, the items its message names, each with the trailer that
  does, the items whose files it changes, and every file with how many lines came and went. Enter or a click opens an
  item, and Escape goes back a step.
- **From an item**, its commits are a list like the others: enter or a click opens one.
- **In text,** as in an item's body, a document, a commit's message, or the list of problems, a word of 7 to 40 hex
  digits is a link if git has such a commit, and plain if not. Code blocks stay as they are.
- What leads somewhere is blue and underlined: here the hashes, and the ids on the commit's screen.

## Out of scope

- A diff: files show only their names and counts.
- Changing a commit.

## Done when

- Task to commit to task and on works with keys and with the mouse, and Escape goes back through each.
- A merge, a first commit, a file that's renamed or isn't text, and a hash that's no commit are each shown right.

## Links
