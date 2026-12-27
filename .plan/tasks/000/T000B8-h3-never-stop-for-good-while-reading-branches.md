---
id: T000B8
title: Never stop for good while reading branches
kind: task
status: done
parent: T0007F
labels: [bug, core]
finished: 2026-12-27
---

# T000B8: Never stop for good while reading branches

Reading the branches can stop for good: the terminal UI's counts and what's at risk then never arrive, and a command never ends.

What a plan works out once is behind a lock. Since 0.6.0 (T0007C), reading the branches used the thread pool there. A thread of the pool that waits for a piece of its work takes up another meanwhile, and if that one needs the same lock, it waits for itself. It takes a branch that moved since the last run, or a clone where nothing has been read yet, and the timing.

## Scope

- Nothing that's worked out behind a lock uses the pool.

## Done when

- A test keeps every thread of the pool busy, and each of these is worked out all the same.
- Reading many branches and worktrees takes as long as before.
