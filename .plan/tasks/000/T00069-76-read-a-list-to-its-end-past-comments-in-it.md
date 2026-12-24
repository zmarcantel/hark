---
id: T00069
title: Read a list to its end, past comments in it
kind: task
status: done
parent: T00060
labels: [bug, core]
finished: 2026-12-24
---

# T00069: Read a list to its end, past comments in it

Where a list in the front matter is written over several lines, hark takes it to end at a line that starts with `#`, or with a `]` by itself, though YAML goes on. What's after that line is left out when the list is compared or changed. `check` finds nothing wrong with such a list. All of this is so in v0.3.1.

```yaml
labels:
  - x
# why these
  - y
```

- **A merge loses what a branch did.** One branch adds `- z` at the end and the other sets the status. git says that it merged, and `z` is gone.
- **A change moves an entry to another field.** With `requires` under `labels`, neither indented, and a comment between T00001 and T00002, `hark unrequire T00003 --on T00001,T00002` says "requires nothing", and leaves `- T00002` as a label. `check` passes, with a warning about its capitals.
- **A change is refused** in other such lists, as the plan would no longer be valid.

hark writes lists on one line, so it takes one written by hand. The entries of v0.4 are on lines of their own, which would make it common.

The cause is `Doc::span` in `change/edit.rs`.

## Done when

- Each of these is a test, for every field that's a list, and with a `]` by itself.
- No comment is lost by a merge.
