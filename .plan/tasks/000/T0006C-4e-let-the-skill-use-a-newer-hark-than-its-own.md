---
id: T0006C
title: Let the skill use a newer hark than its own
kind: task
status: done
parent: T00060
labels: [bug, skill]
finished: 2026-12-24
---

# T0006C: Let the skill use a newer hark than its own

The skill runs the hark that's installed only if it has the same minor version as the skill, before 1.0. With hark 0.4 installed and the skill still at 0.3, it fetches and runs 0.3. That one can't read a plan in v0.4's format, so agents would stop at the first plan that's migrated, with the right hark installed.

## Done when

- The skill runs an installed hark that's the same version as it or newer, whatever the version.
- An older one is still passed over for the skill's own.
