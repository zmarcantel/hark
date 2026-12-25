---
id: T00072
title: Forget the column after 3J on the last line, as vim does
kind: task
status: done
parent: T00062
labels: [bug, tui]
finished: 2026-12-25
---

# T00072: Forget the column after 3J on the last line, as vim does

In the body editor, `3J` on the last line, or `J` with any count from 3 up, leaves the cursor in the first column, as vim does. But hark still remembers the column it was in before, and vim forgets it. So the next `gj` goes back to the old column. No text is lost, but what's typed next goes in the wrong place.

`J` and `2J` do nothing there, and rightly keep the column. The rule for them, in `crates/hark-tui/src/edit_text/vim.rs`, passes over the count.

The comparison with vim finds it now and then, with new random commands each time, so it fails a run of the tests that has nothing wrong with it. It did on `main`, on macOS, after 0.5.0. It's in 0.4.0 too.

## Scope

- `J` with a count of 3 or more on the last line forgets the column.
- A case in the tables in `crates/hark-tui/src/edit_text/vim/tests.rs`: `one` after `$`, `3J`, `gj` has the cursor on the first letter.

## Done when

- `just vim` passes, with `PROPTEST_CASES=20000`, for each of these as `PROPTEST_RNG_SEED`: 15413413215162175273, 14225312454803340548, and 6989279009069483428.
