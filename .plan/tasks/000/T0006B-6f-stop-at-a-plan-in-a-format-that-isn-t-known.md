---
id: T0006B
title: Stop at a plan in a format that isn't known
kind: task
status: done
parent: T00060
labels: [feature, core]
finished: 2026-12-24
---

# T0006B: Stop at a plan in a format that isn't known

v0.4 changes what's in the files, and a plan will say which format it's in, as `format` in `.plan/config.yml`. v0.3.1 only warns of that setting, and can write to a plan that it can't read right. A v0.3 that stops has to be out before any plan is migrated. The rest is in [the design](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md).

## Scope

- A `format` other than this version's own stops every command that reads the plan, and says what to upgrade: hark, the hooks, and the skill. It tells agents not to edit the files instead.
- One that can't be read stops it too, and is never taken for none.
- The hooks let through a commit that doesn't touch the plan, and merges and pushes of what's on the remote already. They renumber nothing.

## Done when

- v0.3.2 neither shows nor changes a plan with `format: 0.4.0`, by any command or from the terminal UI.
- With the hooks, code can still be committed, merged, and pushed there.
