---
id: T00007
title: Set up publishing to crates.io
kind: task
status: todo
parent: T00001
labels: [release]
assignees: [zach]
requires: [T00002, T00003, T00004, T00005]
---

# T00007: Set up publishing to crates.io

crates.io only trusts a workflow with a crate that exists, so `scripts/publish-crates` publishes the first version of the
four by hand. That can't be taken back, so it waits for everything that could still change the code. Then each crate is
told to trust `release.yml`, and the token is revoked.

## Links

- Requires: [T00002: Never let init touch a plan made while it was asking](T00002-3o-never-let-init-touch-a-plan-made-while-it-was.md),
  [T00003: Pass every test on GitHub](T00003-2v-pass-every-test-on-github.md),
  [T00004: Build and run on Windows](T00004-3f-build-and-run-on-windows.md),
  [T00005: Set up GitHub for releases](T00005-g9-set-up-github-for-releases.md)
