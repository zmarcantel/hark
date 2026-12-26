---
id: T000B2
title: Follow a team's old name through every merge
kind: task
status: done
parent: T00092
labels: [bug, core]
finished: 2026-12-26
---

# T000B2: Follow a team's old name through every merge

Items keep the name that a team had, and hark follows it to the name it has now. It gave up after as many renames as there are teams, though a merge leaves one team fewer. So after `ux` became `design`, `design.mobile` was merged into `ads`, and `ads` into `design`, an item that names `ux.mobile` had no team, and the merge was refused.
