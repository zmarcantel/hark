---
id: T000C0
title: Put right a paste and the keys guide in vim mode
kind: task
status: done
parent: T000B9
labels: [bug, tui]
assignees: [zach]
started: 2026-12-29
finished: 2026-12-29
---

# T000C0: Put right a paste and the keys guide in vim mode

## Scope

- **A block typed over several lines goes wrong.** With the text `"a\naa\naaa"` and the keys
  `ia-b<Esc> gj v j o j <Esc>`, hark's vim mode and vim differ. To see it:
  `PROPTEST_RNG_SEED=16300145539355834561 PROPTEST_CASES=20000 just vim`.
- **The keys guide doesn't say that `u` won't take back** what the palette changed.

## Done when

- A test has those keys, and is seen to fail without the fix.

## Notes

The keys in the first turned out to be right in hark. In a vim with a screen they end where hark's do, typed slowly or all at once. A vim that runs a script never draws, and keeps to a column that the cursor has left, so it was the comparison that had to change.
