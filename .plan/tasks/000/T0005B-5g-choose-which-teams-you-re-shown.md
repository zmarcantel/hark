---
id: T0005B
title: Choose which teams you're shown
kind: task
status: done
parent: T00050
labels: [feature, core]
assignees: [zach]
requires:
  - T00058
started: 2026-12-25
finished: 2026-12-25
---

# T0005B: Choose which teams you're shown

Someone may want to see a team they aren't in, or not one that's below theirs. They say so on top of the teams they're in:

```
hark teams show +payments -ux.mobile.ios
```

## Scope

- It's kept in git's config for the clone, as `hark.teams`, and not in your own settings file. That one is for every project, and two projects can have teams of the same name when you want only one of them.
- So all of a clone's worktrees have it, and it's never committed. Another clone has its own.
- It's read through git, so clones can share one by their remote's address, with `includeIf "hasconfig:remote.*.url:…"` in `~/.gitconfig` (git 2.36 or later). A clone's own comes before a shared one. hark never writes to `~/.gitconfig`.
- `hark teams show` also says what's set, and clears it.
- A team that isn't in the plan is refused when it's set. One that's gone since is told of, and passed over.
- It never moves a date, and a view that it changes says so.

A list for one view, applied after this one, can come later if it's missed.

## Done when

- Two projects that each have a team `payments` can differ in whether it's shown.
- Set in a clone, it holds in each of its worktrees.
- The [guide to settings](../../../docs/guide/settings.md), beside what it says of your own file, tells which of worktrees and clones share it, and has an example of sharing it between clones by address, for both `https://` and `git@` ones.

## Links

- Requires: [T00058: Find and show a team's work](T00058-f1-find-and-show-a-team-s-work.md)
