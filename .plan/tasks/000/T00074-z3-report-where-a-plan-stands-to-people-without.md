---
id: T00074
title: Report where a plan stands to people without hark
kind: task
status: done
parent: T00073
labels: [feature, cli]
assignees: [zach]
started: 2026-12-25
finished: 2026-12-25
---

# T00074: Report where a plan stands to people without hark

A page that says where a plan stands, for people who won't install hark or read a repository: clients, managers, sponsors.

```sh
hark report -o status.html
hark report T00001 --since 2w -o status.html
```

## Scope

- **What's in it:** each milestone with how much is done, its due date, its likely date, and why it's late if it is; open decisions, waits, and holds; and with `--since`, what was finished and which dates moved.
- **As HTML, Markdown, CSV, or JSON,** by the file's name or `--format`. The HTML is one file, with no scripts, that loads nothing from elsewhere.
- **CSV has a row for each item,** with its milestone, status, due date, and likely one, for those who work in a spreadsheet. It's written by hark, and not by a template, so that a comma or a quote in a title is right.
- **What's left out, unless it's asked for:** items' text, emails, commits, who does what, and who is away and when. A date that's late for someone's days off says only that fewer people are there. `--people` has the names. `--where` leaves items out altogether.
- What the page is made from is the same as the JSON, and is documented. It may change until 1.0, with release notes that say how, and is locked then, as the plan's format is.
- The built-in page is a template in sections with names, so that a template of one's own needn't make it again.
- A page in the guide, with a workflow that publishes the report from CI.

## Out of scope

- Charts, and a page that updates by itself.
- Templates of one's own, colours, and logos.

## Done when

- Tests show that nothing on the list of what's left out is in any of the four, from a plan that has all of it, unless it's asked for.
- A title with HTML in it is shown as it's typed.

## Notes

The template library, Tera, came in with this rather than with templates of one's own, as the built-in page is one. It adds one library to the program, and none that it needs.

The title is "Where the plan stands" and not the repository's name, which a client may not be meant to see. Colours, a logo, and a title are settings in the next task.
