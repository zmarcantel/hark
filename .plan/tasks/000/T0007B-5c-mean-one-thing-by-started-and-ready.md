---
id: T0007B
title: Mean one thing by started and ready
kind: task
status: done
parent: T00073
labels: [bug, core]
assignees: [zach]
started: 2026-12-25
finished: 2026-12-25
---

# T0007B: Mean one thing by started and ready

An item that's started on a branch isn't in `next`'s Ready, but `is:ready` finds it and the JSON says `ready: true`. A branch that only sets the status, with no trailer and no id in its name, isn't noticed. One that sets it back to todo is still said to have started it.

## Scope

- **What says that a branch started an item:** its status there, if the branch's own commits changed it, and also when they changed it back. Only when they didn't: the branch's name, a link, or a trailer, for commits made without the hooks.
- The branch is compared with where it left main, and never with main as it is, which would blame it for what main has done since.
- **One answer everywhere:** `next`, `list`, `mine`, `is:ready`, the terminal UI, and the JSON. `ready` is false once an item is started on a branch, which the release notes say, as scripts may read it.
- Other statuses that a branch sets are read in the same way.
- **What can't be read is unknown, and not "no":** in a shallow clone, or one without its files, where nothing is fetched for this. It then goes by names, links, and trailers.
- Every remote's main is left out, and so are a merge queue's branches.
- **The guide and the skill say:** main is the plan, and a branch is a proposal until it's merged. "Started on" is a hint, as of the last fetch, and its absence says nothing. What others have to see, such as a question, goes on main.

## Out of scope

- Fetching, asking a site, or guessing that a branch was squashed.
- Changing a status on main for what a branch says.

## Done when

- Tests have a branch that: only sets the status; sets it back; has only a name; has only a trailer; is behind main; and was merged in part. Every view and the JSON agree on each.

## Notes

For the release notes: `ready` is now false in JSON, and `is:ready` finds nothing, for an item that is started on a branch. In 0.5 both went by main alone, so a script that reads `ready` will see fewer.
