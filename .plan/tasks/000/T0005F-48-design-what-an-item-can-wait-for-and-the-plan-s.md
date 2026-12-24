---
id: T0005F
title: Design what an item can wait for, and the plan's format
kind: task
status: todo
parent: T00035
labels: [planning, core]
---

# T0005F: Design what an item can wait for, and the plan's format

Work can only wait for another item. It can't wait for a supplier, a date, or a change of mind. And a plan doesn't say which
format it's in, so the format can't change without older versions misreading it or refusing it with a confusing error.

hark is before 1.0 and has no users but its maintainer, so v0.4 may break the format: the aim is the best format, not the most
compatible one.

Three made-up auditors, in data modeling, file formats, and how formats evolve, went over a first version, and two made-up
project managers went over it and what the auditors said. That tests the design, and isn't what real users said.

## Design: what an item waits for

- **One list, `requires`, with a kind for each way that a wait can end.** An entry's only key is its kind:

  ```yaml
  requires:
    - item: T00005
    - event: {what: "supplier delivers", expected: 2027-03-03}
    - date: {on: 2027-03-03, why: "embargo lifts"}
    - hold: {why: "waiting on budget", review: 2027-02-01}
  ```

  | Kind    | Ends when                  | Covers what's under the item |
  |---------|----------------------------|------------------------------|
  | `item`  | It's done.                 | No                           |
  | `event` | Someone says it happened.  | No                           |
  | `date`  | That day comes.            | Yes                          |
  | `hold`  | Someone lifts it.          | Yes                          |

- **An event is an item outside the plan,** so it works as one does: the whole can't be finished without it, and what's under
  it can. `expected` places it in the schedule and never ends it. Something in the plan is required as an item.
- **A date or a hold says "not yet" of the work itself,** so of all that's under it.
- **Whether a kind covers what's under an item belongs to the kind,** in the code: a `match` with no catch-all. It isn't written
  in the file, where it could be set wrongly.
- **An item's own waits stop it being finished,** as a required item does now. `hark status done` names them, and they're ended
  first. It can be started early, with a hint, as now.
- **What comes from above only shows.** What's under a date or a hold is shown as waiting, isn't ready, and is scheduled so,
  but anyone may start or finish it. That goes for what's under a decision too.
- **Upwards nothing is copied.** A parent is finished after what's under it, so a wait below shows in its dates.
- **All of them must end.** Several are fine, and the latest decides.
- **`why` is required for a hold,** and `what` for an event: without them nobody knows in a month what it was.

## Design: dates

- **An event whose expected day has passed is late,** and shown as what's overdue is. The schedule takes it as coming today at
  the earliest, and says "late, unconfirmed". Its owner's `standup` asks whether it has come.
- **`review` is a reminder,** and schedules nothing.
- **What's on hold, or waits for an event with no `expected`, has no dates** and takes nobody's time. Nor has what requires it.
- **Due, with no date to be done by, is at risk,** and says what it waits for. What's on hold itself isn't: it says "on hold,
  was due January 5".
- **Work that's in progress can wait too.** What remains of it isn't scheduled until then, and it isn't called stale.
- **Waiting work stays in a milestone's size and progress,** and is shown apart: "6 of 14 done, 5 waiting".
- **`check` never fails because of what day it is,** or CI would fail on a commit that hasn't changed.

## Design: what a version doesn't know

```rust
enum Requirement {
    Item(ItemId),
    Event { what: String, expected: Option<Date> },
    Date { on: Date, why: Option<String> },
    Hold { why: String, review: Option<Date> },
    Unknown { tag: String, source: String },
}
```

- **An entry is understood whole, or is unknown whole.** So is one of a known kind with a key that isn't known.
- **An unknown entry counts as not ended,** so the item waits. It's taken to cover what's under the item, as that only shows.
  Dates say "can't tell", never "on track".
- **On an item that's done or dropped it's only a warning:** the version that knew it saw it end.
- **A likely slip, such as `itm`, fails `check`,** and the item waits all the same. So do two kinds in one entry, a bare id, and
  a value of the wrong type. None of them stops the plan being read.
- **It's kept as its exact text,** with its comments and quotes, through every change.
- **Its text is someone else's.** In a terminal it's one line with nothing invisible or acted on, its tag cut to 40 characters and
  its text to 120. JSON has all of it, escaped. Graphs never have it.

## Design: how it's written and merged

- **One entry on a line,** even if there's only one. Any YAML is read, and only this is written. The bare form,
  `requires: [T00005]`, goes away.
- **`what` and `why` are always quoted,** since `why: Acme, Inc` would be read as `Acme` and a key of its own. They keep to the
  rules for titles.
- **Changing one entry leaves the others' lines alone,** comments too.
- **Items are merged as a set.** Of other kinds, an entry that both branches changed is merged by its parts, and is a conflict
  where both changed the same one, or one removed it. Two dates are never left where one was moved twice.
- **The body's `- Requires:` line lists items only,** for good.
- **In JSON,** `requires` has the kinds, and items have `blocked`, true or false, as a list of ids can't say it.

## Design: the plan's format

- **`format: 0.4.0`, first in `.plan/config.yml`,** is the first version of hark that reads the plan as it's written. It's checked
  against a list of formats in the code, not hark's own version. With none, the plan is from before v0.4.
- **It changes when the oldest hark that accepts it would,** given a plan with the change, report an error, call something
  ready, done, or on time that isn't, or lose something in writing. Anything else is only added.
- **A newer format than hark knows stops it:** "this plan needs hark 0.5.0 or later; you have 0.4.2". So does one that can't be
  read, which is never taken for none.
- **Entries are read by their shape, not by `format`.** A branch from before a migration can be merged on GitHub, where no hook
  runs. A mix fails `check` and can still be read, and `hark migrate` puts it right. No shape or name is ever used again to
  mean something else.
- **Only `hark migrate` moves the format,** never the use of a feature. It can be run again, covers the archive, has
  `--dry-run`, and says to upgrade everyone and CI first. It moves no dates.
- **v0.4 reads older plans, and changes them only once they're migrated.** Writing the format before, so that people needn't
  upgrade together, is for the next time that the format breaks.
- **0.3.1 is out already,** and isn't reliably stopped: it only warns of `format`, and can still write to a migrated plan.

## Done when

- The design is agreed, and there's a task for each part of it.
