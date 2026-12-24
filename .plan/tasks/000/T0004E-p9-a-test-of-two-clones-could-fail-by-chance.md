---
id: T0004E
title: A test of two clones could fail by chance
kind: task
status: done
parent: T00053
labels: [bug]
impact: S
finished: 2026-12-23
---

# T0004E: A test of two clones could fail by chance

The test that two clones can make an item of the same title failed in CI, on Linux, with nothing near it changed. Each new
file's name has two random letters, so that the two are different files. One run in about 200 had both draw the same ones,
and git then stops at a conflict, as it should.

## Done when

- The test can't fail by chance, in practice.
