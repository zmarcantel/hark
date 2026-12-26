---
id: T00078
title: Start new items from the project's own templates
kind: task
status: done
parent: T00073
labels: [feature, cli]
assignees: [zach]
started: 2026-12-25
finished: 2026-12-25
---

# T00078: Start new items from the project's own templates

Each new item starts with the same outline, which is a lot for an idea of one line, and not every team's idea of a good task.

## Scope

- **`task.md`, `milestone.md`, and `decision.md` in `.plan/templates/tasks/`** are what new items of each kind start with, where they're there. Otherwise it's what it is now. An empty one gives an item with only its title.
- **`hark new --template N`** takes another. `N` is a name, so that `bug` is `.plan/templates/tasks/bug.md`, or a path, from where the command is run. With a `/` in it, or an ending such as `.md`, it's a path. A name that isn't there is an error that says which there are.
- **`hark new --bare`** gives only the title, whatever the templates say.
- It's one of `--template`, `--bare`, and `--body-file`.
- **An empty body is kept:** `--body-file -` with nothing in it now writes the outline.
- The folder is named for `.plan/tasks/`, which has every kind of item too. Those for reports are in `reports/` beside it: neither kind of template would fail as the other, but give something odd.
- The terminal UI's new item, and `new --from`, start with the same templates.
- They're plain Markdown, that goes under the title, with nothing filled in. Nothing checks that the sections are kept.
- Answering a bare decision adds its Outcome section.
- The guide and the skill say so. What's added to the plan's layout is shown before it's made.

## Out of scope

- Labels, estimates, or anything else but text from a template.

## Done when

- Tests have each kind with and without a template, a name, a path, a name that isn't there, an empty template, `--bare`, and an empty body.
- A bare decision can be answered.
