---
id: T00029
title: Write guidelines for the terminal UI
kind: task
status: done
parent: T00028
labels: [tui, docs]
started: 2026-12-22
finished: 2026-12-22
---

# T00029: Write guidelines for the terminal UI

The terminal UI has rules, and they are only in the code and in what was agreed as each screen was made. Written
down, a new screen looks and works like the others from the start, and a rule can be argued with in one place.

## Scope

One page in `docs/`, linked from CONTRIBUTING, with what's already agreed:

- **Links:** blue and underlined means "this takes you somewhere": a reference in text, or the id or hash in a list's
  row. That's the default, and a list can turn it off, as the main views do: every row opens there, so marking each says
  nothing. Bold blue without an underline is a heading.
- **Keys, tabs, and buttons** do something rather than lead somewhere, so they don't look like links.
- **Danger:** a question whose yes loses work, or can't be undone, starts on No, and its Yes is red.
- **Undo:** on an item's page it's for that item; on a screen of many, for the last change to any.
- **Escape** goes back one step. In vim's keys it never closes the editor.
- **Colors, the bottom bar, messages, and lists:** what each is for, as the code has them now.

## Done when

- Each rule says what to do and why, with an example.
- Where the UI breaks one, that's fixed or has a task.
