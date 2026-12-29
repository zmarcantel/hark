---
id: T000C0
title: Put right a paste and the keys guide in vim mode
kind: task
status: todo
parent: T000B9
labels: [bug, tui]
---

# T000C0: Put right a paste and the keys guide in vim mode

## Scope

- **A block typed over several lines goes wrong.** With the text `"a\naa\naaa"` and the keys
  `ia-b<Esc> gj v j o j <Esc>`, hark's vim mode and vim differ. To see it:
  `PROPTEST_RNG_SEED=16300145539355834561 PROPTEST_CASES=20000 just vim`.
- **The keys guide doesn't say that `u` won't take back** what the palette changed.

## Done when

- A test has those keys, and is seen to fail without the fix.
