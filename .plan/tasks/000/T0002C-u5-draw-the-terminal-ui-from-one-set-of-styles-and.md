---
id: T0002C
title: Draw the terminal UI from one set of styles and parts
kind: task
status: done
parent: T00028
labels: [tui, chore]
requires:
  - T00029
started: 2026-12-22
finished: 2026-12-22
---

# T0002C: Draw the terminal UI from one set of styles and parts

The terminal UI's raw colors are in one place, `theme.rs`, but what they're used for isn't: each screen decides again
that a warning is yellow, how a chosen button looks, or how a dialog says its keys. So they've come to differ.

## Scope

One layer that screens draw with, by what a thing is rather than how it looks:

- **Styles by meaning,** such as a warning, a hint, a heading, or what's chosen, for the TUI's own drawing and for the
  lines it shares with the command line. A screen names no color.
- **Parts** that are now drawn by hand in several places: a row of choices or buttons, a field's label, a heading over a
  list, a dialog's line of keys, the raised band, an empty list, and work that's going on.
- Every screen moved to it, keeping to the guidelines.

## What breaks the guidelines now

Each is put right as its screen is moved:

- **Headings:** "Linked from" and "Contents", beside a document and in Coverage, don't turn blue when the keyboard is in
  their list.
- **Links:** a document's "Linked from" and the rows of Problems open items, and don't mark their ids as links.
- **"Holds up 3"** is yellow in Decisions, and gray in Now and on the command line.
- **Work that's going on** is all gray in Coverage, and orange for "reloading…".
- **Choices** that aren't chosen are filled in a question, and bare in a form.
- **Dialogs:** some ask their question on the border, and some never say which keys work, or word it their own way.
- **Empty lists** differ in their words, their color, and where they say so.
- **Longer than its room:** the list of commands has no scroll bar, and Stack doesn't say there's more.
- **The bottom bar** has more than one name for what tab does, and leaves it out on an item's page.

## Done when

- None of those is left.
- No screen names a color or builds a style of its own, and a test says so.
- Each part is drawn by one function.
- The pictures in `crates/hark/tests/looks` change only where a guideline says they should.

## Links

- Requires: [T00029: Write guidelines for the terminal UI](T00029-q9-write-guidelines-for-the-terminal-ui.md)
