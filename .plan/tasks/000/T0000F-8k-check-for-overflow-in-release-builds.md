---
id: T0000F
title: Check for overflow in release builds
kind: task
status: todo
parent: T0000B
assignees: [zach]
---

# T0000F: Check for overflow in release builds

The tests run with overflow checks and the released program without. Try `overflow-checks = true` in
`[profile.release]`, and measure with `just bench` what it costs.
