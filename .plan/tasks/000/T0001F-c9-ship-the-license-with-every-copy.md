---
id: T0001F
title: Ship the license with every copy
kind: task
status: done
parent: T00001
labels: [release, chore]
assignees: [zach]
started: 2026-12-21
finished: 2026-12-21
---

# T0001F: Ship the license with every copy

The license asks that every copy of hark come with its terms, or a link to them. The five crates and the skill's own
directory had only its name, since `LICENSE.md` is above them all.

- Each crate that's published has `LICENSE.md` in it, and so does the skill's directory.
- `SKILL.md`, `plugin.json`, the marketplace's entry, `pyproject.toml`, and `Cargo.toml` all name the same license.
- A test compares each copy with the first, and each name.
