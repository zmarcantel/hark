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
- The plan doesn't say which format it's in, so the format can't change safely.
- v0.4 may break the format, as hark is before 1.0 and has one user. We want the best format, not the most compatible.

It was put to made-up reviewers: auditors of data models, file formats, and how formats evolve; project managers; groups of
developers; and experts in Rust, versioning, and editing files. That tests the design, and isn't what real users said. `date` was a kind of its own when they saw
it, and is now a `hold` with a day.

## What an item waits for

One list, `requires`. Each entry has one key, its kind.

```yaml
requires:
  - item: T00005
  - event: {what: "supplier delivers", expected: 2027-03-03}
  - hold: {why: "embargo", until: 2027-03-03}
  - hold: {why: "waiting on budget", review: 2027-02-01}
```

| Kind    | For                             | Ends when                              | Work under the item |
|---------|---------------------------------|----------------------------------------|---------------------|
| `item`  | something in the plan           | that item is done                      | carries on          |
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

- **`format: 0.4.0` in `.plan/config.yml`** is the first hark that can read the plan as it's written. Only a missing one means v0.3. One
  that's newer stops hark, with how to upgrade; one that's unreadable, in conflict, or not a known format stops it as a mistake.
- **Compatible releases** (same major, or same minor before 1.0) add only what's safe to ignore. **Breaking releases** may add kinds and
  change shapes, and raise the format at most once each. So after 1.0, a new kind of wait needs a major release.
- **Safe to ignore** means that an older hark still reads the plan, calls nothing ready, done, or on time that isn't, and loses nothing
  when it writes. This replaces the rule in CONTRIBUTING.
- **Whatever isn't safe to ignore says which format it needs:** a kind, a key, a field, a setting, or a file. Every change and
  `check` compare that with the plan's format.
- **`teams` isn't safe to ignore,** as dates would differ. v0.5 raises the format, once, for teams and for part-time and away. Only
  plans that use them need to migrate.
- **A hark that's too old stops,** for reading too. It gives the commands to upgrade hark, hooks, and skill, and tells agents not to
  edit the files. Commits that don't touch the plan go through, as do merges and pushes of plan changes that are on the remote already.
  It renumbers nothing. Its merge driver, which can't see the format, merges what it understands and leaves the rest as a conflict.
- **Only `hark migrate` raises a plan's format.** Until then a newer hark reads and changes the plan as it is, and refuses only what that
  format can't hold.
- **Every hark reads all formats since v0.3 for good, and writes them all** until a major release drops one, said a release ahead.
- **`migrate`** reads and writes, and skips what's right already. It covers the archive, can be run again, and has `--dry-run`, and `--to`
  for an earlier format than the newest. It rereads what it wrote to prove that the meaning is the same. A conflict marker anywhere
  stops it before it writes; a file that it can't convert is left alone and named. It says what to upgrade first: people, CI, agents'
  skills, and anyone on v0.3.1 or older, which don't look at `format`.
- **`hark init`** writes the newest format. A format is frozen once released, and no real plan moves to it before.
- **No schema, lock file, or partial reading:** a schema can give a kind's shape, not what ends it.
- **Text never changes its meaning,** nor does a missing field. A new meaning gets a new name.
- **A mix,** such as after an old branch is merged on GitHub, can be read. What's older than the plan's format is a warning, and what's
  newer fails `check`.
- **Mistakes** fail `check`; the plan is still read, the item waits, and the text is kept: a kind hark doesn't know, no kind or two, a
  value of the wrong type or missing, a date that isn't real, an exact duplicate, a likely slip, or a key with no value, as in
  `what: Acme, Inc`. Any other unknown key is kept and warned about.

## In the code

- One model, with no versions in it. Reading and writing are at the edges.
- **Pin on change.** Each field has one current reader and writer, shared by all formats. When a release changes its shape, the old pair
  moves to a module named for the last format that used it.

  ```
  format/version.rs         which shape each format uses, for each field that ever changed
  format/requires.rs        current: entries with a kind
  format/v0_3/requires.rs   pinned: plain ids
  ```
  ```rust
  enum Format { V0_3, V0_4 }                            // breaking formats only
  impl Format { const fn spelling(self) -> Spelling }   // match, no `_`

  enum Wait { Item(ItemId), Event{..}, Hold{..}, Unknown{..} }

  impl Requires {                                       // each entry keeps its text, comments, and unknown keys
      fn read(lines) -> Result<Requires, Problem>;      // any shape; isn't told the format
      fn waits(&self) -> impl Iterator<Item = &Wait>;
      fn shapes(&self) -> Shapes;                       // for `check` to find a mix
      fn needs(&self) -> Format;                        // compared with the plan's before writing
      fn add / replace / remove(&mut self, ..);
      fn write(&self, to: Shape) -> Result<Lines, CantHold>;
      fn merge(base, ours, theirs) -> Merged;
  }
  ```
- **When to pin:** a changed shape, never a new kind. **What to pin:** how one value is spelled. Entries, comments, merging, and YAML
  helpers stay shared. The current code calls the pinned, never the reverse, and the shape that's found picks the reader. Pinned
  behaviour is frozen; its code may follow the model.
- **Merging:** items as a set. Other kinds: new entries from both sides stay; one that both changed merges key by key. The same key
  changed two ways, a change against a removal, or no clear pairing is a conflict, never two entries. It writes the newer shape of the
  two sides.
- **Layout:** one entry on a line, `what` and `why` always quoted, untouched lines left alone. A comment belongs to the entry on its
  line, or the next one. The body's `- Requires:` line lists items only.
- **Unknown text** is shown on one line, made harmless and cut short, and is never in a graph.
- **`--format json`** gives each wait, its kind, and the item it comes from.
- **Tests:** a frozen sample plan for each format; the last released binary of each format, in CI, against what the new build writes, and
  the reverse; every kind through every format; merges with each side in each shape.

## Order of work

- **v0.3.2:** lists cut short at a comment; renumbering that picks the wrong item; likely dates of milestones that require work
  elsewhere; stopping at a plan whose `format` it doesn't know; and the skill accepting a newer hark.
- **v0.4:** the format and `migrate`; entries with kinds; waiting; the waiting list; counting work a milestone needs from elsewhere; a
  milestone's old and new likely dates, with what moved them, waits included.
- **v0.5:** teams, workload, part-time and away, `catchup`, what one team waits for from another.
- **Backlog:** one command to upgrade hark, hooks, and skill; following main live; teams in the terminal UI; its item suggestions.

## Done when

- The design is agreed, and there's a task for each part of it.
