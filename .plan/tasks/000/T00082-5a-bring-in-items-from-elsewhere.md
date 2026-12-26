---
id: T00082
title: Bring in items from elsewhere
kind: task
status: todo
parent: T00062
labels: [feature, cli]
---

# T00082: Bring in items from elsewhere

A plan that's elsewhere has to be typed again, or turned into JSON for `hark new --from`.

Every source means something a little different by a status, a parent, or an estimate: a spreadsheet, issues on GitHub or GitLab, Jira, a `TODO.md`. Each would need its own rules, and looking after, for what most do once.

## Notes

- CSV may be enough of a way in for most of them, as many trackers can write it. `hark new --from` could read it as it does JSON, with nothing added if a row is wrong.
- An agent with the skill can turn most things into the JSON now.
- Changing items from a spreadsheet that was written earlier isn't meant here: it would undo what was changed since.

## Done when

- It's decided which sources are worth it, and what each one's words mean in a plan.
