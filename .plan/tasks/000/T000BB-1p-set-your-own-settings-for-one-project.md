---
id: T000BB
title: Set your own settings for one project
kind: task
status: todo
parent: T000C9
labels: [feature, core]
---

# T000BB: Set your own settings for one project

Let each person set things for one project in their own settings file, as `~/.hark.yml` is for every project today.

```yaml
# ~/.hark.yml
tui:
  opening_tab: outline
projects:
  github.com/zmarcantel/hark:
    tui: {opening_tab: now}
```

## Scope

- **A project is named by where it was cloned from:** host and path, without the login, the scheme, or `.git`. One entry
  then does for SSH and HTTPS, and for every clone and worktree.
- **What's under it is what the file can have already,** and comes before the same setting outside `projects`.
- **`hark config` says where a value came from,** down to the project's entry, and warns of an entry it can't read.

## Out of scope

- Which teams you're shown: `hark teams show` keeps that in git's config, for each clone.
- Following the remote live, which is [T00052](T00052-8z-follow-the-main-branch-live-in-the-terminal-ui.md): it would
  be turned on here.

## Settled

- **Any remote counts,** so a fork whose `upstream` is the project matches. Where two entries match, `origin`'s comes
  first.
- **A repository with no remote matches nothing.**
- **The name is host and path only,** as in the example above.

## Done when

- Two projects open on different tabs, by one file.
- The same entry matches a clone by SSH, one by HTTPS, and a worktree.
- The settings guide says so.
