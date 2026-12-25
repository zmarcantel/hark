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

It doesn't say why anyone's away. After someone's last day they're given no work, and open work that's only theirs counts
as nobody's. They stay in the file, as finished work names them.

An estimate means the same whoever does it: `1d` is the project's day, and takes longer in shorter ones.

## Teams

```sh
hark teams add ux --lead dana
hark teams add ux.mobile --member lee,kim
hark assign --teams ux.mobile T00012
```

The name says what a team is in: `ux.mobile` is in `ux`, which has to be there first. Members do a team's work, and leads
answer for it. They're in `.plan/teams.yml`, and `hark teams` lists them.

What's under an item has its teams, unless it has some of its own. An item with neither has the teams of whoever it's
assigned to, so in many plans only the milestones need one.

`hark teams edit ux --rename design` takes the teams below along, and `hark teams remove growth --into ads` merges two.
Neither changes an item: the file keeps the old name, and items that have it mean the new team.

`next`, `standup`, `waiting`, `workload`, `catchup`, and `people` show a team's part of the plan:

| | Shows |
| --- | --- |
| `--team` | what your teams have themselves, and how much there is a level down and up |
| `--team ads` | the same, for a team you name |
| `--everyone` | everyone's, in any team or none |

`T` does it in the terminal UI, and `team:ux.mobile` in a [search](search.md). You can also
[choose which teams you're shown](settings.md#which-teams-youre-shown).

## Likely dates

Once work has estimates, hark lays it all out in time. The Gantt chart draws that, and `hark forecast T00001` gives one
item's date. What it goes by:

- **The order of `hark next`.** What's in progress is finished first. Then whoever is free takes what matters most.
- **Who has it.** Nobody does two things at once. Work that nobody has goes to whoever is free, or will be sooner; if it's
  a team's, to someone in that team or one below it.
- **The days they work**, as above.
- **What it waits for**: other items, and events, links, and holds outside the plan.

A team with nobody in it to do its work has no likely date for it.

When a date has moved, ask why:

```sh
hark forecast T00001 --since 2w              # or a tag, a branch, a date, last-release
```

It lists each change that moved it, and by how much: work added, a new estimate, a late delivery, someone's days off.

## Who has too much

`hark workload` shows how much work each person has left, by milestone, with when that's due and when they're likely done.
It also says who has nothing open, who leaves before their work is likely done, and what nobody has. With `--team`, it's
what the teams have.

`hark waiting` lists what the plan waits for from outside, and who to ask. With `--team`, what the team waits for from
other teams comes first, and what they wait for from it, with the last day each can be done and still be in time.

## When you've been away

`hark catchup` says what happened in the meantime: what changed of yours, what was finished and decided, what's blocked
now, and which likely dates moved and why. It starts from your last commit before a break of three working days or
more; `--since 2w` says otherwise. `hark catchup T00001` is about one milestone and all that it needs, and
`--for ana` is for someone else.
