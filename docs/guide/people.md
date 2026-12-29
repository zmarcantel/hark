# People, teams, and dates

None of this is needed to begin with. A plan of one person's can do without people, estimates, and due dates; each part
here works as soon as you give it something to go by.

## Who there is

`hark people add ana --name "Ana Silva" --email ana@work.example` puts someone in `.plan/people.yml`, under a short
handle, and `hark people add --me` puts you there, as git knows you. hark knows who you are by git's `user.email`, or by
`me` in your own [settings](settings.md).

An item's `owner` answers for it, and its assignees do it:

```sh
hark owner ana T00012
hark assign ben T00012         # or add ben, to have several
hark watch add T00012          # you hear of it in hark mine
```

## When they work

Someone works the project's days, `work` in its [settings](settings.md), unless you say otherwise:

```sh
hark people away 2027-03-01..2027-03-12 ana    # days off, the first to the last; without a name, yours
hark people away 2027-03-01..2027-03-12 ana --back    # they work after all: the days as they were given
hark people edit ana --days mon,tue --hours 6  # part-time; none for each puts it back
hark people edit sam --left 2027-01-29         # their last day
```

It doesn't say why anyone's away. After someone's last day they're given no work, and open work that's only theirs
counts as nobody's. They stay in the file, as finished work names them.

An estimate means the same whoever does it: `1d` is the project's day, and takes longer in shorter ones.

## Teams

```sh
hark teams add ux --lead dana
hark teams add ux.mobile --member lee,kim
hark assign --teams ux.mobile T00012
```

The name says what a team is in: `ux.mobile` is in `ux`, which has to be there first. Members do a team's work, and
leads answer for it. They're in `.plan/teams.yml`, and `hark teams` lists them.

What's under an item has its teams, unless it has some of its own. An item with neither has the teams of whoever it's
assigned to, so in many plans only the milestones need one.

`hark teams edit ux --rename design` takes the teams below along, and `hark teams remove growth --into ads` merges two.
Neither changes an item: the file keeps the old name, and items that have it mean the new team.

`next`, `standup`, `waiting`, `workload`, `catchup`, and `people` show a team's part of the plan:

| | Shows |
| --- | --- |
| `--team` | what your teams have themselves, and how much there is a level down and up |
| `--team ads` | the same, for a team you name |
| `--team ads --deep` | that team and all the teams in it, however far down |
| `--everyone` | everyone's, in any team or none |

`--deep` is for whoever leads teams of teams. `standup` then has a few lines for each team: what's late by a date of its
own, what's blocked, and what's in progress. `waiting` leaves out what those teams wait for from each other. `workload`
has a line for each team, and under it the milestones that its part of is likely late.

`T` does it in the terminal UI, and `team:ux.mobile` in a [search](search.md). You can also
[choose which teams you're shown](settings.md#which-teams-youre-shown).

## Taking work

`hark next` lists what's ready. To start the first of those, in one step:

```sh
hark next --take                      # or narrowed: --label api, --team ads, --where 'impact:>=L'
```

It's for several agents, or several of your own worktrees, that each look for something to do: an item is given out
once, however many ask at the same moment. When there's nothing left that's ready and that nobody has, it changes
nothing and exits with 3.

However you start an item, with `hark status in-progress`, `hark branch`, or a `Starts:` trailer, it's refused when
someone else has it, or when another worktree of the clone has begun it. The first two are refused as well when your
clone can see that someone else has started it: on [main as others have it](git.md#branches), whatever it's called, or
on [a branch that counts](git.md#whose-branches-count).

```text
error: T00012 is in progress in another worktree, /work/two (branch ana/queue), since 2027-02-01; to start it all the
same: hark status in-progress --force T00012
error: T00014 was started on origin/main by ben, last fetched 2027-02-01; to start it all the same: hark status
in-progress --force T00014
```

- **It goes by the plan's files in each worktree,** committed or not. Set an item back to `todo`, merge it, or remove the
  worktree, and it's free again. Nothing else is kept.
- **Between clones, it goes by your last fetch.** Two people can start the same item until one has pushed and the other
  has fetched. `hark next` begins with how far main, as others have it, is ahead of you, on how many items, and when
  you last fetched. See [what you can see of others' work](git.md#what-you-can-see-of-others-work).
- **In one worktree, whoever is the same person isn't stopped.** Two agents there can both start an item by its id, but
  `--take` never gives it to both.
- In the terminal UI, the status dialog shows who has the item, so you can start someone else's. For what's begun
  where your plan doesn't say so yet, it asks whether to start it all the same.

## Handing work off

When you've finished your part and someone else has the next, such as a review or a test, hand it to them:

```sh
hark status handed-off T00012 --assign uma --why "ready to test"
hark status handed-off T00012 --assign qa      # or a team, for whoever in it takes it up
hark status in-progress T00012                 # Uma starts on it
hark status handed-off T00012 --assign ben --why "breaks on Safari"
hark status done T00012                        # or it's good as it is
```

- **Whoever is named has it, and nobody else.** Whoever had it before becomes a watcher. Someone has to be named, and it
  can be `me`.
- **They see it first,** as `Handed to you`, in `next`, `mine`, `standup`, and the terminal UI, with who it's from, for
  how long, and why.
- **It isn't done.** What requires it waits, and a milestone counts it apart: `3/7 done · 1 handed off`.
- **The estimate stays as it is,** and what's left of it is the next one's work. hark can't know how much that is, so
  say it with `--remaining 2h`, or let whoever has it now set it. Likely dates go by it, and allow nothing for another
  round.
- **`## Handoffs` in the item keeps a line for each,** such as `- 2026-12-19  carla → uma: breaks on Safari`. It's for
  people to read, and yours to change.

A commit can do it too, with `Hands-off: T00012 uma` as a [trailer](git.md#trailers).

A review is one item, however often it goes back and forth. Pieces that would each have an estimate of their own are
several items. If you need to tell stages apart, such as `in-review` and `in-testing`, make them a group of labels in
the [settings](settings.md).

Two branches that hand an item to different people are a conflict when they're merged, for you to settle. A team can't
have the same name as a person, since an item can be assigned to either.

## Likely dates

Once work has estimates, hark lays it all out in time. The Gantt chart draws that, and `hark forecast T00001` gives one
item's date, and `hark forecast` that of every open milestone. What they go by:

- **The order of `hark next`.** What's in progress is finished first. Then whoever is free takes what matters most.
- **Who has it.** Nobody does two things at once. Work that nobody has goes to whoever is free, or will be sooner; of
  several who are free, to who would have it done first. It doesn't wait for someone faster who's still busy, so give work
  to someone if that's who should do it. If it's a team's, it goes to someone in that team or one below it.
- **What's left of it.** What's in progress counts in full until you say what remains:
  `hark estimate --remaining 1d T00004`.
- **The days they work**, as above.
- **What it waits for**: other items, and events, links, and holds outside the plan.

A team with nobody in it to do its work has no likely date for it.

An asterisk marks a date that goes by work nobody has: hark took someone to do it, and they may not. `forecast`, a
report, and the Gantt chart all mark them, and the JSON says `on_untaken`. With only one person in the plan, or none,
nothing is marked.

When a date has moved, ask why:

```sh
hark forecast T00001 --since 2w              # or a tag, a branch, a date, last-release
```

It lists each change that moved it, and by how much: work added, a new estimate, a late delivery, someone's days off.
Without an item, `hark forecast --since 2w` has every milestone's date then and now, and how far it moved.

To ask "what if", make the change, look, and keep it or undo it with git:

```sh
hark assign ben T00012 && hark people away 2027-02-01..2027-02-12 ben
hark forecast --since HEAD                   # what that did to each milestone
git restore .plan                            # or commit it; this undoes all that isn't committed or staged there
```

What a branch does to the dates can be asked without switching to it:
`hark forecast --since main --until ana/T00012-retry` compares it with where it left main, as of today.

## Who has too much

`hark workload` shows how much work each person has left, by milestone, with when that's due and when they're likely
done. It also says who has nothing open, who leaves before their work is likely done, and what nobody has. With
`--team`, it's what the teams have.

`hark waiting` lists what the plan waits for from outside, and who to ask. With `--team`, what the team waits for from
other teams comes first, and what they wait for from it, with the last day each can be done and still be in time.

## When you've been away

`hark catchup` says what happened in the meantime: what changed of yours, what was finished and decided, what's blocked
now, and which likely dates moved and why. It starts from your last commit before a break of three working days or
more; `--since 2w` says otherwise. `hark catchup T00001` is about one milestone and all that it needs, and
`--for ana` is for someone else.

`--mine` begins with where you were: each item you have in progress, with the last paragraph of its notes and its last
commits, or with none in progress, the last one you finished; and the first three of what's next. That's by the plan
that's checked out, where you were working. In a plan with nobody else in it, `hark catchup` does so by itself. So the
last thing to write in an item's notes, before you stop, is what you'd want to read when you're back.

In the terminal UI, `gc` is this, with where you were first, and `gs` is the standup: each item in them opens with enter.
To have it show your teams' work from the start, put `opening_team: mine` under `tui` in [your settings](settings.md).

With no break to start from, or nothing new since it, as when you come back to a project you'd shelved, the page goes
back two weeks or 20 of your commits, whichever is further, and says so. `catchup_days` and `catchup_commits`, under
`tui` in [your settings](settings.md), change that.
