---
id: T0000D
title: Say the right thing of a symlink that's outside the repository
kind: task
status: done
parent: T0000B
labels: [bug]
assignees: [zach]
finished: 2026-12-21
---

# T0000D: Say the right thing of a symlink that's outside the repository

`hark graph -o` onto a symlink of your own, elsewhere, is refused as "a symlink in the repository". Either write
through it, since it's yours, or say what it is. The message also runs into the one around it: "can't write link.md is a
symlink".
