---
id: T00094
title: Change nothing but the plan when amending a commit
kind: task
status: todo
parent: T00092
labels: [bug, core]
---

# T00094: Change nothing but the plan when amending a commit

To put the plan's change in a commit, hark amends it (`hooks/commit.rs`), and that changes more than the plan:

- People's own hooks run again. A `prepare-commit-msg` that puts a ticket first gives `ABC-7 ABC-7 x`, and a `post-commit` runs twice.
- It's signed with the default key, whatever key it was signed with, or though `--no-gpg-sign` was given.
- A merge or a rebase given `-S` loses its signature where an id is renumbered (`hooks/reconcile.rs`).
- With no `--allow-empty`, amending `Fixes:` out of an empty commit is refused by git, and the commit still finishes the item.
- `commit.cleanup=strip` can drop a line that starts with `#`.

## Done when

- Each is right, or said plainly where it can't be, and has a test that fails without the fix. Those of signatures sign with SSH keys made for the test.
