---
id: T00002
title: Never let init touch a plan made while it was asking
kind: task
status: done
parent: T00001
labels: [bug]
assignees: [zach]
started: 2026-12-21
finished: 2026-12-21
---

# T00002: Never let init touch a plan made while it was asking

`init` looks whether `.plan/` is empty, asks its questions, and only then writes. A plan made meanwhile, by another
`init` or a `git pull`, gets its `config.yml`, `people.yml`, and `README.md` written over. If the first `init` then
fails, it takes the whole of `.plan/` away, with everything that was in it.

## Done when

- It looks again just before it writes, and refuses if anything is there by then.
- What it takes away when it fails is only what it made.
- A test makes a plan while an `init` waits for an answer, and finds it untouched.
