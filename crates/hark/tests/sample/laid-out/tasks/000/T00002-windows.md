---
id: T00002
title: 'Windows: "line endings"'
kind: task
status: todo
parent: T00001
# Where it's written so.
labels: [io, "net"]  # two of them
requires:  # each in its own shape
  - 'T00007'  # quoted
  # Ask ben.
  - event:  # by post
      what: 'the "supplier", T00008'
      expected: 2020-01-01
  - hold:
      until: 2099-05-01
      # Legal said so.
      why: embargo
      # Ask again in May.
  - hold:
      why: "it's late"
      until: 2020-01-01
zebras: [ux.mobile]
estimate: {total: 2d, remaining: 4h}
---

# T00002: Windows: "line endings"

Each line of this ends as Windows has it.

## Notes

- A note.

## Links

- Requires: [T00007: Design](T00007-design.md)
