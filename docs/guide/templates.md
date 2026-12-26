# Starting items your own way

`hark new "Resume downloads"` makes an item with an outline under its title: what it is and why, its scope, and when
it's done. Your project can have its own instead, for each kind of item:

```
.plan/templates/tasks/
  task.md
  milestone.md
  decision.md
```

They're plain Markdown, and go under the new item's title as they are. An empty file gives an item with only its title.
Where there's none for a kind, it's hark's own outline.

```markdown
What someone can do once this is done, in a sentence.

## How we'll know

## Notes
```

The terminal UI's new item, and `hark new --from`, start with the same ones.

## Others

Any other file there is a template by its name: `hark new "Crash on resume" --template bug` starts with
`.plan/templates/tasks/bug.md`. With a `/` or a `.` in it, it's a path instead, from where you are: `--template
~/mine.md`.

`--bare` gives only the title, whatever the templates say, for an idea that's one line so far. `--body-file` is for a
body that's written already, `-` being stdin.

## Good to know

- Templates only give text. An item's labels, estimate, and the rest are options of `hark new`.
- Nothing holds an item to the template it was made with, and changing a template changes no item.
- Write links as from an item's file, which is two folders down: `../../../docs/style.md` is `docs/style.md`.
- A decision's answer goes under `## Outcome`, which is added when it's answered if the template has none.
- A template can't be a symlink.
