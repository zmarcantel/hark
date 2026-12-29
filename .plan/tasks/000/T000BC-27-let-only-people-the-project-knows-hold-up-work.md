---
id: T000BC
title: Let only people the project knows hold up work
kind: task
status: todo
parent: T000B9
labels: [bug, core]
---

# T000BC: Let only people the project knows hold up work

Anyone can write in a branch that they've started every item, and hark believes it. In 0.7.0, a stranger's branch of
one commit that starts all three items of a plan, once fetched as `gh pr checkout` would, makes `hark next` say that
nothing is ready, and `--take` finds nothing. It's only in the clone that fetched it, but following the server would
bring it to everyone.

## Scope

- **A claim holds up work only from someone the project trusts.** A branch on the project's own remote does, as pushing
  there takes permission. A branch from anywhere else does only if its commits' author is in `people.yml`.
- **Anyone else's is shown and stops nothing:** one line for an item, however many there are.
- **`people.yml` is read from your main branch,** never from the branch that makes the claim.
- Someone else's claim is accepted by assigning them on main.

## To settle

- How a branch that was fetched from elsewhere is told from one of your own, and what a plan with no `people.yml` does.
- An email in a commit can be made up. Here that reaches one clone, and `--force` gets past it. What comes from a server
  goes by the account the server names instead.

## Done when

- A test has the stranger's branch above, and `next` offers all three items.
- One has the same branch by someone in main's `people.yml`, and one by someone who's only in the branch's.
