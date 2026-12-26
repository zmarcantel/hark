# Reports

`hark report` writes a page that says where the plan stands, for people who won't install hark or read a repository:
clients, managers, sponsors.

```sh
hark report -o status.html                         # the whole plan
hark report T00001 --since 2w -o status.html       # one milestone, and what changed in two weeks
hark report                                        # as Markdown, here in the terminal
```

It begins with what's overdue or likely to be late, in a sentence. Then it has each open milestone, how much of it is
done, when it's due and when it's likely done, and why, if it's late or has no date; the decisions still to be made;
what's waited for or on hold; and what's in progress. With `--since`, it also has what was finished and how far each
date moved. `--since` takes what `hark since` does: a tag, a branch, a commit, a date, a time like `2w`, or
`last-release`. A version will do for its tag, and `0.6` is all of 0.6: from `v0.6.0` with `--since`, and up to the last
of its patches, such as `v0.6.2`, with `--until`. The likely dates are those of
[`hark forecast`](people.md#likely-dates).

`--until` tells of the plan as it was at such a point: what was open then, when that was likely done, and all that had
been finished by then, that point included. With `--since` too, it's what was finished between the two.

```sh
hark report --until 0.6 -o 0.6.html                # everything up to and including 0.6, and its patches
hark report --since 0.5 --until 0.6 -o 0.6.html    # all that was finished since 0.5.0
```

A milestone that's in another comes right after it, further in, and what the outer one says is done takes in all that's
inside it. The milestones worked on the latest come first, and in each, what has the greatest impact, with the newest
first of what matters as much. `--sort-milestones late` begins with what can't say when it will be done, then what's the
most days late; `plan` keeps to the order of the plan. `--sort-items` takes `newest` or `plan`. A project can choose its
own, for when neither is given:

```yaml
# .plan/config.yml
report:
  sort:
    milestones: late
    items: newest
```

With many of them, `--depth 1` shows only the outer ones, and `--depth 2` those right inside them too. None is lost
sight of: the one that they're in says how many more are inside, and how many of those are overdue or likely late, and
the sentence at the top counts them all.

The file's name says what's written, or `--format` does:

| Ending | What it is |
| --- | --- |
| `.html` | One page, that has no scripts and loads nothing from anywhere, so it can be sent as it is. |
| `.md` | The same in Markdown, for an email or a wiki. |
| `.csv` | A row for each item, with its milestone, status, due date, and likely one, for a spreadsheet. |
| `.json` | All of it, for a script. |

In the CSV, a title that a spreadsheet would run as a formula, such as one that starts with `=`, has an apostrophe
before it.

## What's left out

A report never has the text of an item, a commit, or an email address. It says who does what, and whose days off make
something late, only with `--people`; without it, a date that's late for someone's days off says only that fewer people
are there.

[A backlog](waiting.md#the-backlog) is one line at the end, by its own title: "Backlog: 8 items, not planned yet".
There's none if nothing is open in it. What's in it isn't listed, nor are its decisions, unless a milestone waits for
them; all of it is still in the CSV and the JSON's `items`. `hark report T00062`, of that one, says how many are in it,
and with `--format csv`, which. What's in progress in a backlog is shown with the rest, as "not in a planned milestone".

`--where` leaves items out altogether: they're neither named nor counted.

```sh
hark report --where '-label:internal' -o status.html
```

A label that no item has is an error, so that a slip in its name can't let into a report what was to be left out. To
have one that's known even when nothing has it, as a report made by itself each morning needs, name it in the settings,
in a [group of labels](settings.md#groups-of-labels).

Titles, and what's waited for or why it's on hold, are in it as you wrote them. If those name someone, or say what a
client shouldn't read, so does the report: look it over before you send it.

## Your own look

A report is headed with the name of your repository, so that `radio-app` is Radio App. A project can say its name, and
have its logo and colours:

```yaml
# .plan/config.yml
report:
  title: Radio App
  logo: logo.svg        # an .svg, .png, or .jpg in .plan/, of a megabyte at most
  colors:
    light: {accent: "#0b6bcb"}
    dark: {accent: "#58a6ff", background: "#0d1117"}
```

If your repository's name isn't for clients to see, give it a title. There's one logo for both themes, so take one that
can be seen on both. The page is light or dark as its reader's computer is.

`accent` is for links and how much is done, `late` and `good` for what they say, and `text`, `quiet`, `lines`,
`background`, and `panel`, behind the summary, for the rest. Any that you leave out stay as they are. hark warns of text
that would be hard to read, by the contrast that accessibility guidelines ask for.

## Your own template

To change more than that, make a template. `--template acme` takes `.plan/templates/reports/acme.html` for a page,
`acme.md` for Markdown, and `acme.csv` for a CSV. With a `/` or a `.` in it, it's a path instead, from where you are.

It can take hark's and replace only some of its blocks:

```html
{% extends "report.html" %}
{% block footer %}<p>Questions? status@acme.example</p>{% endblock footer %}
```

```sh
hark report --since 2w --template acme -o status.html
```

The blocks are `header`, `summary`, `milestones`, `decisions`, `waits`, `progress`, `finished`, `backlog`, and `footer`;
and in the page, `title`, for the browser's tab, `style`, and `policy`, which lets the page load nothing from elsewhere.
`{{ super() }}` in one is what hark's has there. Or start from the whole of it:
`hark report --print-template --format html` prints it.

A template is given what's [in the JSON](#whats-in-the-json), and for a page `logo` and `colors` too. It has only what
the report may show: nobody is named without `--people`. A block with no such name, a field that isn't there, and words
outside every block are errors, which say where.

These are [Tera](https://keats.github.io/tera/) templates. They're much like Jinja's, but a filter's arguments have
names, as in `default(value="none")`, and there are components in place of macros. hark adds two filters: `day` writes
a date as `Dec 25`, or in full with `day(full=true)`; and `cell` is for a CSV, where every value needs it:

```
Name,Due
{% for i in items %}{{ i.title | cell }},{{ i.due | cell }}
{% endfor %}
```

A template can't read a file or run a program, and hark gives up on one after ten seconds. By then, one that's made to
do harm could still use up your computer's memory, or crash hark. Neither changes the plan, but take a template from
someone else only if you'd trust them that far.

## From CI

This publishes the page on GitHub Pages each morning and after each push. Anyone can read a site there, even a private
repository's, unless your organization restricts it.

```yaml
# .github/workflows/status.yml
name: status
on:
  push:
    branches: [main]
  schedule:
    - cron: "0 6 * * 1-5"
permissions:
  contents: read
  pages: write
  id-token: write
jobs:
  publish:
    runs-on: ubuntu-latest
    environment: github-pages
    steps:
      - uses: actions/checkout@v7
        with:
          fetch-depth: 0
      - run: pipx install hark-tasks
      - run: mkdir site && hark report --since 2w -o site/index.html
      - uses: actions/upload-pages-artifact@v5
        with:
          path: site
      - uses: actions/deploy-pages@v5
```

`fetch-depth: 0` is for `--since`, and for how long something has been waited for: both are read from the history.

## What's in the JSON

Every form is made from this and nothing else. The names may change until hark 1.0, and the release notes will say how;
from then on they're kept. A day is like `2027-02-26`, and what isn't known or wasn't asked for is `null`, or an empty
list.

- `title`, of what it tells of, and `project`; `day`, which it's of; `until`, the tag, branch, or day that was asked
  for; `since`, the same for what it's compared with, and `since_day`; and `people`, whether it says who does what.
- `headline`, how the open milestones are doing; how many are `late`: overdue, likely to be late, or due with no likely
  date; `on_untaken`, whether the likely date of any depends on work that nobody has; and `summary`,
  what was finished and what's to be decided.
- `milestones`: those that are open, each right after the one that it's in.
  - `id`, `title`, `status`, `within`, the title of the milestone it's in, and `depth`, how many of those listed it's
    in.
  - `hidden`, with `--depth`: the `count` of those inside it that aren't shown, and how many of them are `overdue`,
    `late`, or `undated`, with neither a due date nor a likely one.
  - `done` of `work`, and `decided` of `decisions`: its tasks and decisions, with those of every milestone in it.
  - `due`, `likely`, and `finished`; `on_untaken`, whether `likely` depends on work that nobody has; `late`, and by how many days, `days_late`; and `days_overdue`, how many days ago
    it was due.
  - `why`: a few lines on why it's late, has no likely date, or moved.
  - With `--since`: `was_there`, `was_due`, `was_likely`, and `moved_days`, which is less than none if it's sooner.
  - `owner` and `assignees`, with `--people`.
- `finished`, with `--since` or `--until`: each milestone that anything was finished in, by `id` and `title`, the
  milestone it's `within`, whether it's `done` the day it was `finished`, and how many `days_late` that was; and its
  `items`, each with `id`, `title`, `kind`, `impact`, and `day`. What's in no milestone is last, under one with no `id`.
- `decisions` still to be made: `id`, `title`, `milestone`, `due`, `days_overdue`, `owner`, and how many items
  each `holds_up`.
- `waits`: `kind` (`event`, `link`, or `hold`), `what` for, its `url`, `until` when, whether that's `late`, `since`
  when, the `id`, `title`, and `milestone` of the item that waits, how many it `holds_up`, and who to `ask`.
- `backlogs`: `id`, `title`, and how many `items` are open in it, but for what's in progress.
- `in_progress`: `id`, `title`, `milestone`, the `backlog` that it's in if no milestone has it, `status`, the day it was
  `started`, and `assignees`.
- `items`: a row of the CSV each: `id`, `title`, `kind`, `status`, `milestone`, `due`, `likely`, `on_untaken`, `late`,
  `started`, `finished`, `owner`, and `assignees`.
