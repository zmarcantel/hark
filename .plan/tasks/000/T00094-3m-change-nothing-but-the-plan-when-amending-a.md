---
id: T00094
title: Change nothing but the plan when amending a commit
kind: task
status: todo
parent: T00092
labels: [bug, core]
---

# T00094: Change nothing but the plan when amending a commit

The amend runs people's own hooks a second time, so that a ticket's prefix is added twice. It signs with the default key whatever the commit was signed with, or though `--no-gpg-sign` was given. It can leave an empty commit still finishing an item after its trailer is taken out. Renumbering drops a signature made with `-S`.
