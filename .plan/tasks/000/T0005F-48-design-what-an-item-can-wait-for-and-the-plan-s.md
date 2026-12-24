---
id: T0005F
title: Design what an item can wait for, and the plan's format
kind: task
status: done
parent: T00035
labels: [planning, core]
finished: 2026-12-24
---

# T0005F: Design what an item can wait for, and the plan's format

- Work can only wait for another item: not for a supplier, a day, or a change of mind. So work that's put off is still offered as
  ready, and still takes people's time, which makes dates wrong.
- Before 1.0 the format may break: hark has one user, and we want to reach 1.0 soon, with the best format rather than the most
  compatible.

It was put to made-up reviewers: auditors of data models, file formats, and how formats evolve; project managers; groups of
developers; and experts in Rust, versioning, and editing files. That tests the design, and isn't what real users said. `date` was a kind of its own when they saw
it, and is now a `hold` with a day.

It first had a format for each breaking version, `hark migrate`, and a tag on plain ids too. That was built in part and taken out: a list
that takes either shape needs none of it. Tagging the ids of this plan also made older branches conflict wherever they had started work
on an item that requires something.

## What an item waits for

One list, `requires`. Each entry is an id, or a mapping with one key, its kind.

```yaml
requires:
  - T00005
  - event:
      what: "supplier delivers"
      expected: 2027-03-03
  - hold:
      why: "embargo"
      until: 2027-03-03
  - hold:
      why: "waiting on budget"
      review: 2027-02-01
```

| Kind    | For                             | Ends when                              | Work under the item |
|---------|---------------------------------|----------------------------------------|---------------------|
| an id   | something in the plan           | that item is done                      | carries on          |
| `event` | something outside the plan      | someone says it happened               | carries on          |
| `hold`  | we're choosing not to do it yet | `until` comes, or someone lifts it     | shown as waiting    |

- **An event can be late, and a hold can't.** `expected` is a forecast, and never ends an event. A hold's `until` ends it, and without
  one it stays until it's lifted.
- `what` and `why` are required. `expected`, `until`, and `review` are optional. Several entries are fine, and all must end.
- **The item itself** isn't ready until they have. It can be started early, with a hint. `hark status done` refuses, and names the
  command that ends the wait.
- **Work under a hold** is shown as waiting, isn't offered as ready, and is scheduled for after. Anyone may still start or
  finish it. It's the same under a decision, which changes format.md, where nothing under a decision waits for it.
- **Work under an event or an item** isn't affected. They delay the finish of what they're on.
- **Upwards nothing is copied.** Except for a decision, a parent is finished after its children, so their waits show in its dates.
- **Waiting** means open, and held by an event or a hold, its own or one from above. Work that requires an open item is
  blocked, as now, and counted apart.
- **Ending a wait** removes the entry, and git has the record. A hold whose `until` has come needs nothing done. A line in the body
  could be added later without breaking the format; an entry that's kept and marked as ended couldn't.
- **An item marked done with a wait left on it,** by a merge or by hand: `check` fails, but only warns for a hold with `until`.

## Dates and views

- **`until` is the first day that work may start,** by the local date where hark runs. Work that waits for an event is scheduled from
  the working day after `expected`.
- **An event that hasn't come by its expected day is late:** highlighted as overdue work is, and scheduled as coming today at the
  earliest, "late, unconfirmed". `standup` asks its owner about it.
- **No likely date** for what's on hold with no `until` or under it, what waits for an event with no `expected` or for a kind hark doesn't know, or
  anything that requires these or has them open under it. Only work that's itself held back takes nobody's time.
- **At risk:** due, with no likely date, and it says why. Not what's on hold with no `until` or under it, which is neither at risk nor overdue: "on
  hold, was due January 5". A milestone with a held task under it is at risk.
- **Work in progress can wait too.** What's left isn't scheduled till then, and it isn't stale.
- **Size and progress** count waiting work, and show it apart: "6 of 14 done, 5 waiting".
- **`review`** schedules nothing. Once it has passed, the owner's `standup` and the waiting list say so.
- **The waiting list** has everything that's waiting: for what, why, how long (from git), and how much it holds.
- **`check` never fails because of what day it is.**
- **Commands:** `require` and `unrequire`, which change this list today, take the new kinds too.

  ```
  hark require T4 --event "supplier delivers" --expected 2027-03-03
  hark require T4 --hold "embargo" --until 2027-03-03
  hark require T4 --hold "waiting on budget" --review 2027-02-01
  hark unrequire T4 --event "supplier delivers"
  ```
  The same text again with another date changes the entry. Before holding something with work under it, `require` says how much that
  holds. `unrequire --event` or `--hold` with no text will do where there's only one, and otherwise lists them.

## The plan's format

- **Before 1.0, every plan is v0,** and says nothing of it. What can be written in more than one shape is read in any of them: today an
  entry of `requires` is an id or a mapping, and a third shape could join them.
- **The shape is told by what's written,** never by trying each until one fits: text is an id, and a mapping is a wait, named by its key. So
  no entry can be two things, and a mistake can be named.
- **One way to write each thing.** An item is always a plain id, and there's no `item:` key. A list of only ids has a line for each too.
- **v0 may break.** An older hark needn't read what a newer one writes. The release notes say how each field changed, well enough that
  an agent can change a plan by them, and there's no code to migrate one.
- **At 1.0 the format is locked:** what's redundant goes, and plans say `format: 1` in `config.yml`. It's a number of its own, not
  hark's version. hark stops at one that it doesn't know, which it has done since v0.3.2.
- **`check` tells of anything out of format,** so CI needs no check of its own that a merge took the format back.
- **Mistakes** fail `check`; the plan is still read, the item waits, and the text is kept: a kind hark doesn't know, no kind or two, a
  value of the wrong type or missing, a date that isn't real, an exact duplicate, a likely slip, or a key with no value, as in
  `what: Acme, Inc`. Any other unknown key is kept and warned about.

## In the code

- One model, `Wait`, with a case for an item, an event, a hold, and one that isn't known, which has its text.
- **Reading and every way of writing change together.** Reading alone would lose waits: `require` writes the list anew, without what isn't an id.
- **A change is to an entry.** The others keep their lines, comments, and unknown keys.
- **Merging:** items as a set. Other kinds: new entries from both sides stay. One that both changed in different ways, or that one changed
  and the other removed, is a conflict, never two entries.
- **Renumbering** changes ids that are entries, and never the text of a wait.
- **Layout:** `requires` has an entry on each line, ids too, and nothing in braces, so that branches that change different ones can be
  merged. `[a, b]` and `{a: b}` are read, and any command that reads the plan writes them out over lines, and says so. Not in a dry run, nor
  while something else is changing the plan or git is partway through a merge or the like. `what` and `why` are always quoted when a command writes
  them, and what's typed keeps its quotes. An entry with a mistake in it stays as it was typed. A comment belongs to the entry on its line, or the next one. The body's `- Requires:` line lists items only.
- **Unknown text** is shown on one line, made harmless and cut short, and is never in a graph.
- **`--format json`** gives each wait, its kind, and the item it comes from.

## Order of work

- **v0.3.2,** which is out: lists cut short at a comment, renumbering that picked the wrong item, and wrong likely dates.
- **v0.4:** entries that aren't ids; events and holds; the waiting list; counting work a milestone needs from elsewhere; a milestone's
  old and new likely dates, with what moved them, waits included.
- **v0.5:** teams, workload, part-time and away, `catchup`, what one team waits for from another.
- **Backlog:** one command to upgrade hark, hooks, and skill; following main live; teams in the terminal UI; its item suggestions.

## Done when

- The design is agreed, and there's a task for each part of it.
