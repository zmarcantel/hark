---
id: T0006F
title: Test that no shape of a field is lost or misread
kind: task
status: done
parent: T00035
labels: [test, core]
assignees: [zach]
requires:
  - T00070
started: 2026-12-24
finished: 2026-12-25
---

# T0006F: Test that no shape of a field is lost or misread

How we know that nothing in a plan is lost or misread now that a field can have more than one shape. What each feature needs is tested with that feature; this is what goes across them, in [the design](T0005F-48-design-what-an-item-can-wait-for-and-the-plan-s.md).

## What must always hold

1. **Any shape is read,** alone or beside the others, and means the same however it's laid out.
2. **Nothing is lost.** Comments, unknown entries and keys, line endings, and lines that nobody changed stay byte for byte.
3. **A plan with only ids is as before.** hark writes nothing in it that v0.3.2 can't read.
4. **What isn't known is safe.** Its item waits, `check` fails and names it, and the rest of the plan can be used.
5. **All or nothing.** A change that's refused or stopped partway leaves every file as it was.

## A sample plan

One, kept in the tests, with each shape of each field: lists on one line and on several, comments in each place, both line endings, quoted ids, unknown fields, people, an archive, and each kind of wait, right and wrong. Beside it is what hark should make of it, as JSON. A new shape is added to it.

## Tests

| What | Against | How often |
|---|---|---|
| Reading the sample gives what's kept beside it | 1, 4 | every push |
| Every command that writes, on every item of the sample: only the lines it's about change | 2, 5 | every push |
| Made-up lists, a few hundred with a new seed each time: add an entry, take it out, and the file is as it was | 1, 2 | every push |
| Merges: each side with ids, waits, both, or neither, with one, both, or neither changing the same entry, with the hooks and without | 2 | every push |
| Renumbering an id beside entries that aren't ids, and one that's named in the text of a wait | 2 | every push |
| The released hark 0.3.2 on a plan with only ids that this version wrote: `check` passes, and `list` is the same | 3 | every push, on Linux |
| hark's own plan: `check` passes, and no file changes by being read | 3 | every push |
| A plan of 5,000 items: how long it takes to load | | before a release |

Waits are tested by a table, one row for each case: the kind, its dates against today (before, on, after, none), and where it is (on the item, above it, under a decision), with whether it's ready, can be done, is late, and when it's likely done.

## By hand, before v0.4.0

- Give an agent only the release notes and a plan with waits written wrongly, and see that it puts them right.
- Use events, links, and holds from the terminal UI.

Done on 2026-12-24:

- **The notes.** The first agent got every entry of `requires` right, and the `- Requires:` line wrong, since the notes didn't show how it's written. They do now, and a second agent, with a new copy of the plan, got all of it right: `hark check` passed.
- **The terminal UI,** in a terminal on macOS: an event, two links, and a hold were added, a link that didn't say which kind it was got refused with what to type, and an event was taken out.
- **Windows** wasn't tried by hand: CI builds hark there and doesn't test it. Its line endings are in the sample, so those are tested everywhere.

## Done when

- Each row above is a test that has been seen to fail, by breaking what it's for.
- What's done by hand is recorded here, with what was found.

Seen to fail on 2026-12-24, each by breaking what it's for: reading the sample (a date and a comment lost), commands (a comment lost, a day put on the wrong line, a new wait refused), made-up lists (one more entry taken out), merges (the other side's wait lost), renumbering (ids in a wait's text changed), 0.3.2 (one wait left in), and hark's own plan (one list put in brackets). 5,000 items: `list --all` 0.03 s, `next` 0.04 s, `standup --team` 0.14 s, about the same as 0.3.2, and `forecast --since` 0.17 s over 100 changes.

## Links

- Requires: [T00070: Let an item wait for something at an address](T00070-3e-let-an-item-wait-for-a-pull-request-or-an-issue.md)
