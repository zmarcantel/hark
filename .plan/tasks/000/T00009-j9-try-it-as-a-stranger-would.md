---
id: T00009
title: Try it as a stranger would
kind: task
status: done
parent: T00001
labels: [release, chore]
assignees: [zach]
requires:
  - T00008
finished: 2026-12-21
---

# T00009: Try it as a stranger would

On a machine, or an account, that has never had hark:

- [x] `uvx hark-tasks --version`
- [x] `uv tool install hark-tasks`, then the README's quick start, word for word
- [x] `cargo install --locked hark-tasks`
- [x] The plugin, installed in Claude Code, answering "what should I work on next?"

## Links

- Requires: [T00008: Release v0.1.0](T00008-55-release-v0-1-0.md)
