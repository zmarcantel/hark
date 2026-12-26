---
id: T00095
title: Let a tag be pushed where the remote has the commit
kind: task
status: todo
parent: T00092
labels: [bug, core]
---

# T00095: Let a tag be pushed where the remote has the commit

`git tag v1 && git push origin v1` is refused for any error in the plan, however old, when the remote has the commit already. `rev-list --boundary` prints nothing then, so all errors count as new (`hooks/commit.rs`).

The opposite too: a force push over a tip that wasn't fetched isn't checked. `rev-parse --verify` takes any whole hash, there or not (`hooks/mod.rs`), and a plan that can't be read went out.

## Done when

- A push that sends no new commit isn't held up by the plan.
- One over a tip that isn't here is checked against what is known of the remote.
