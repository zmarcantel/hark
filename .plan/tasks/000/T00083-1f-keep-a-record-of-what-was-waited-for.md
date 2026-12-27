---
id: T00083
title: Keep a record of what was waited for
kind: task
status: dropped
parent: T0007F
labels: [feature, cli, core]
requires:
  - T0007E
---

# T00083: Keep a record of what was waited for

`hark waiting` says what's waited for outside the plan, for how long, and who to ask. It doesn't say whether anyone has asked. When a wait ends, nothing in the plan says that it was ever there, though it may be why a date moved.

## Scope

- **`## Waits`,** a section of the item's text, gets dated lines as `## Handoffs` does, by the same code.
- **When a wait ends,** hark adds one: what it was, for how many days, and the day it was expected.
- **When someone has asked,** a command adds one, with what was said if they give it. `hark waiting` says when it was last asked about.
- **`since` and `standup`** have the waits that ended.
- It's for events and links. The JSON and the terminal UI have it too.

## Out of scope

- Somebody to ask for each wait: it's the item's owner, who may be a client that's in `people.yml`.
- Reminders.

## Notes

What the command is called is open.

Dropped on 2026-12-26: Handing off (T0007E) keeps this already: who has it, since when, and why. For other waits, git has when each began and ended.

## Done when

- The name has been chosen.
- Tests have a wait that's asked about twice and then ends, two on one item, and a line that someone has changed.

## Links

- Requires: [T0007E: Hand work off before it's done](T0007E-5j-hand-work-off-before-it-s-done.md)
