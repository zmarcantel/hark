---
id: T00063
title: Write the format before this one
kind: task
status: dropped
parent: T00062
labels: [feature, core]
---

# T00063: Write the format before this one

v0.4 reads an older plan, and changes it only once it's migrated, so everyone has to upgrade together. That's fine for a plan with one person. A new version that also writes the format before its own lets people upgrade when they like, with someone migrating once all have.

It's needed by the next version that breaks the format, not before. [The design](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md) has the rest.

## Notes

Dropped on 2026-12-24: Every hark writes all formats since v0.3, so it's part of T00065 and not work of its own
