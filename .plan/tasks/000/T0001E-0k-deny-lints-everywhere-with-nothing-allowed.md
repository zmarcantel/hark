---
id: T0001E
title: Allow no lint outside of tests
kind: task
status: done
parent: T00001
labels: [maintenance]
assignees: [zach]
started: 2026-12-21
finished: 2026-12-21
---

# T0001E: Allow no lint outside of tests

The workspace denies `unwrap`, `expect`, `panic`, indexing, and writing to the disk directly, and code that ships had
allowed itself some of it all the same: the module that writes, `xtask`, the benchmark, and three whole crates while they
were being tested. A test may do these things, since failing is what it's for. Nothing else may.

- No `allow` or `expect` attribute outside test code: not in a crate, `xtask`, or the benchmark.
- What writes to a disk is a crate of its own, `hark-files`, with its own `clippy.toml`. Nothing else can write.
- A crate's unit tests say what they allow in their own module, not for the whole crate.
- A test looks for allowances anywhere else, so that none comes back.
