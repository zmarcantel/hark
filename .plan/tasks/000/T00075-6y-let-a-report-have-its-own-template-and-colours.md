---
id: T00075
title: Let a report have its own template and colours
kind: task
status: done
parent: T00073
labels: [feature, cli]
assignees: [zach]
requires:
  - T00074
started: 2026-12-25
finished: 2026-12-25
---

# T00075: Let a report have its own template and colours

The report in a company's own look, or with something added or left out.

## Scope

- **Colours, a logo, and a title** as settings in `.plan/config.yml`, which is as far as most need to go.
- **`--template N`,** a path, or a name in `.plan/templates/reports/`: `acme` is `acme.html` there for a report in HTML. Those for new items are in `tasks/` beside it. It writes the final file, whatever that is: nothing is turned from Markdown into HTML. It may take the built-in one and replace only the sections it names, or be a whole one.
- **For a CSV with other columns,** a template has every item that the report may show, and a filter that quotes a value as CSV needs it.
- **`--print-template`** gives the built-in one, to begin from.
- **A section of one's own** can go inside any of ours, and be replaced by a template that builds on that one. One that has no place to go, as when it's misspelled or we've renamed ours, is an error, as Tera has it, and so is text outside of any.
- **A field that isn't there is an error,** with the line, and not a gap.
- **It's given only what the report may show,** so a template can't show a name that `--people` didn't ask for.
- **It can't read a file or run a program, and is stopped if it goes on too long,** as it may have come with someone else's plan.
- The sections' names are kept to as the fields are: they may change until 1.0, with release notes, and are locked then.

## Notes

The library is Tera, of three that were tried on this. By itself it refuses a section with no place to go, text that would be left out, and a field that isn't there, and says where each is. MiniJinja leaves out the first two and says nothing, which is the mistake that matters most here: a company's words gone from its report. Handlebars ends the program on a template that calls itself.

Tera doesn't stop a template that goes on for ever, as MiniJinja can. So it's drawn on a thread of its own, and hark gives up on it after some seconds. What one could use up of memory in that time is still to be tried.

It isn't quite Jinja: `default(value="none")`, and components in place of macros. The guide has to say so.

The colours are hark's own amber and charcoal, which Zach chose over the first ones, that were near GitHub's. With no title set, a report is headed with the repository's name in title case. There's no switch between light and dark, as it couldn't remember, and no word of hark in the footer.

One that goes on for ever is given up on after ten seconds, and one that writes without end after 256 MB. What it uses up of memory by itself isn't limited: doubling a string took 4 GB in half a second. A limit would need an allocator of our own, which is `unsafe`. The guide says to take a template only from someone you'd trust that far, and none is used unless `--template` asks for it.

## Done when

- A template that replaces one section has the others as the built-in page has them.
- Tests hold it to each error and limit above.

## Links

- Requires: [T00074: Report where a plan stands to people without hark](T00074-z3-report-where-a-plan-stands-to-people-without.md)
