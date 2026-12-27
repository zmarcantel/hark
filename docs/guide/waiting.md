# Waiting, pausing, and the backlog

An item can wait for more than other items: something that has to happen elsewhere, or your own choice not to do it yet.
Each goes in `requires`, and `hark waiting` lists them all, with for how long and who to ask,
as the Waiting tab of the terminal UI does.

| | What it's for | Until |
| --- | --- | --- |
| `hark require T00007 --event "supplier delivers" --expected 2027-03-03` | something outside the plan | you say that it happened: `hark unrequire T00007 --event` |
| `hark require T00007 --link github:acme/parser#1234` | the same, at an address | you say that it's over: `hark unrequire T00007 --link` |
| `hark require T00007 --hold "waiting on budget"` | choosing not to do it yet | you lift it, `hark unrequire T00007 --hold`, or the day given with `--until` |

An event or a link holds up only the item that it's on. **A hold is on everything under the item too**, at any depth.

## Pausing work

Put a hold on the item above it all, and lift it to go on. Nothing under it needs changing: what's in progress stays so,
and is only paused.

```sh
hark require T00001 --hold "waiting on budget" --until 2027-03-01
```

With `--until`, likely dates go on from that day. Without a day, what's held has no likely date, and is neither late nor
overdue.

## The backlog

Ideas that aren't planned yet need somewhere to be. In hark, **a backlog is an item on hold with no day given, and
everything under it**. It isn't a kind of item, and its name doesn't matter: call it Backlog, Triage, Icebox, or have one
of each. An item that's only called Backlog, with no hold, is like any other.

To make one, and put something in it:

```sh
hark new "Backlog"                                    # say it's T00062
hark require T00062 --hold "not planned yet"
hark new "Import from a spreadsheet" --parent T00062
```

When something is chosen, move it to where it's planned: `hark move --to T00073 T00071`.

What's in a backlog:

- isn't ready, so `hark next` doesn't offer it, and nobody's time is counted for it;
- has no likely date, and is never late or overdue;
- is in a [report](reports.md#whats-left-out) only as a number: "Backlog: 8 items, not planned yet".

If something in one is started, `hark check` and `hark standup` say so, as either it's planned after all and should be
moved, or the hold is out of date. That's only a warning. Work that was started before the hold was put there is paused,
which is as it should be, and nothing is said. hark goes by the days that git has for both, so a hold that isn't
committed yet, or one from the same day as the work, isn't warned of.

A milestone with such a hold is a goal that's paused. A report still shows it among the milestones, with why it has no
likely date.
