---
id: T000B4
title: Renumber what's required in quotes, with a comment
kind: task
status: done
parent: T00092
labels: [bug, core]
finished: 2026-12-26
---

# T000B4: Renumber what's required in quotes, with a comment

If a requirement was in quotes and had a comment after it, beside an event or a hold, then `hark renumber` of that item, or of any that the file names, was refused: "requires entry 'null'". After a merge that gave two items one id, the hooks couldn't put it right either.

Found by trying every command on the sample plan, for T000AA.

## Done when

- It's renumbered, and the comment stays.
