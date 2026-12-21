---
id: T0000C
title: Install init's hooks without changing directory
kind: task
status: todo
parent: T0000B
labels: [bug]
assignees: [zach]
---

# T0000C: Install init's hooks without changing directory

`init` changes the whole process's working directory while it installs the hooks, and back after. Pass the directory to
what installs them instead (`crates/hark-core/src/change/init.rs`).
