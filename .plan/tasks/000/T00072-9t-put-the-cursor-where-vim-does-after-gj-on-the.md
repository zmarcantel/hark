---
id: T00072
title: Put the cursor where vim does after gj on the last line
kind: task
status: todo
parent: T00062
labels: [bug, tui]
---

# T00072: Put the cursor where vim does after gj on the last line

After `gj` with no line below, the body editor leaves the cursor where it was, and vim moves it. It's rare, and no text is lost: only the cursor's column differs.

At its shortest, on an empty body: `cca-b`, escape, `j`, `3J`, `gj`. Vim puts the cursor at byte 0, and hark at byte 2. The commands before it that fail seem to matter, as with vim the column to keep to is set only by some of them.

The comparison with vim finds it in about 1 of 20,000 random commands, not in every run, so it can fail a run of the tests, here or on CI, that has nothing wrong with it. It's in 0.4.0 too.

## Scope

- What column `gj`, and `gk` at the top, go by after commands that did nothing.
- The commands above, in the tables in `crates/hark-tui/src/edit_text/vim/tests.rs`.

## Out of scope

- Leaving `gj` out of the comparison.

## Done when

- Both of these pass:

  ```sh
  PROPTEST_RNG_SEED=15413413215162175273 PROPTEST_CASES=20000 just vim
  PROPTEST_RNG_SEED=14225312454803340548 PROPTEST_CASES=20000 just vim
  ```
