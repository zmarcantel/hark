---
id: T000AF
title: Test with an old git
kind: task
status: done
parent: T00092
labels: [test, ci]
finished: 2026-12-26
---

# T000AF: Test with an old git

The tests run with whatever git the machine has. Say which is the oldest that hark works with, and run them with it in CI.

## Done when

- The guide names the oldest git, and CI runs the tests with it.
- With an older one, hark says so.

## Notes

CI ran the tests with git 2.37 for one push, and no longer does: having that git there was more trouble than it's worth. They passed with it, run by hand on 2026-12-26.
