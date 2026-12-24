---
id: T00056
title: Say in CONTRIBUTING how the format may grow
kind: task
status: done
parent: T00053
labels: [docs]
requires:
  - T00054
  - T00055
finished: 2026-12-23
---

# T00056: Say in CONTRIBUTING how the format may grow

What keeps older versions working is a rule for whoever adds to the format, and is written nowhere.

## Scope

- **Add a field, not a value.** A new `kind` or `status` stops every older hark.
- **A new field is safe to leave out:** an older hark may show less, but never does harm, and never loses it.
- **Its name is at least two letters off any other's,** or older versions take it for a slip. A test holds the names there are to that.
- **What can't keep to this** waits for a major version, or a release that reads it goes out before one that writes it.
- The README's Upgrading section and the format's list of errors say what's so now.

## Done when

- It's in `CONTRIBUTING.md`, and the test is there.

## Links

- Requires: [T00054: Read a plan that has fields this hark doesn't know](T00054-6u-read-a-plan-that-has-fields-this-hark-doesn-t.md),
  [T00055: Read a config that has settings this hark doesn't know](T00055-7o-read-a-config-that-has-settings-this-hark-doesn.md)
