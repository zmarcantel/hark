---
id: T00095
title: Let a tag be pushed where the remote has the commit
kind: task
status: done
parent: T00092
labels: [bug, core]
assignees: [zach]
started: 2026-12-26
finished: 2026-12-26
---

# T00095: Let a tag be pushed where the remote has the commit

`git tag v1 && git push origin v1` is refused for any error in the plan, however old, when the remote has the commit already. `rev-list --boundary` prints nothing then, so all errors count as new (`hooks/commit.rs`).

The opposite too: a force push over a tip that wasn't fetched isn't checked. `rev-parse --verify` takes any whole hash, there or not (`hooks/mod.rs`), and a plan that can't be read went out.

## Done when

- A tag or a new branch where a remote has the commit isn't held up by the plan. A push to a branch that's there is still checked against it, wherever its commits came from.
- One over a tip that isn't here is checked against what is known of the remote.
- A tag of something other than a commit can be pushed.
