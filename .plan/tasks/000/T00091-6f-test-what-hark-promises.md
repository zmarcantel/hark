---
id: T00091
title: Test what hark promises
kind: task
status: done
parent: T00073
labels: [test, core]
started: 2026-12-26
finished: 2026-12-26
---

# T00091: Test what hark promises

A panel read all 1,060 tests against what hark says it does. 928 are sound. What's missing is mostly where two things meet.

## Done when

- The five wrong tests can fail, and none depends on today's date.
- A changed file is seen to be read again, not taken from the store.
- A hand-off merged with a reassignment is tested.
- `archive`, `renumber`, and `drop` are killed partway, and lose nothing.
- The terminal UI is tested moving an item under another, setting an owner, and leaving the terminal as it was.
- Every sample in the documentation is valid, and every vim key that the guide lists is taken.
- The tests fail if hark panics in a hook, and don't depend on the language, time zone, or editor of whoever runs them.
- Each new test has been seen to fail.
