# The hark format

hark is a small issue tracker kept as Markdown files inside the repository: one file per item, with a prose index
beside them. This document is the specification. The `hark` command implements it, and `hark check` enforces it.

## Layout

```
.plan/
  README.md                 the index, in prose
  tasks/
    000/                    a bucket: the ids T00000 to T000FF
      T00001-listen-offline.md
      T00002-feed-parser.md
      ...
    001/                    T00100 to T001FF
      ...
  archive/                  finished work, moved out of the way, in the same buckets; optional
    000/
      T00001-...
  people.yml                who's who: handles, names, emails, usernames; optional
  teams.yml                 the teams, and who is in each; optional
  config.yml                the plan's settings, written by `hark init`
  templates/
    tasks/                  what new items start with; optional
      task.md
      milestone.md
      decision.md
      bug.md                one of the project's own, for `hark new --template bug`
    reports/                for `hark report --template acme`; optional
      acme.html
```

- **A plan is a `.plan/` with `tasks/` or a `config.yml`.** `hark init` writes both, but git keeps no empty
  directories, so a clone of a plan with no items yet has only the config. `tasks/` is made with the first item.
- **Templates** are plain Markdown, that goes under a new item's heading as it is. `task.md`, `milestone.md`, and
  `decision.md` are for new items of each kind, instead of hark's outline; an empty one gives only the heading. Links
  in one are as from an item's directory. Nothing holds an item to the template it was made with.
- **Settings** live in two places. `.plan/config.yml` holds the plan's policy, shared by everyone: `id_prefix`,
  `random_length`, `stale_days`, `releases` (the tag pattern), `trailers`, `branches.main`, `report.*`, and defaults for
  `gantt.workers`, `graph.*`, `branches.window_days`, `branches.pattern`, and `branches.trailer`. A personal file holds
  preferences: `me`, `keys`, `tui.*`, and your own `gantt.workers`, `graph.*`, and `branches.*`. The personal file is
  the first of `~/.hark`, `~/.hark.yml`, `~/.hark.yaml`, `$XDG_CONFIG_HOME/hark.yml` and `.yaml` (`~/.config` by
  default), or the file `HARK_CONFIG` names. A setting in the wrong file is ignored with a warning; `hark config` lists
  every setting, its value, and where the value came from.
- **`format` in `config.yml`** says which format the plan is in. Until hark 1.0 there's only the one that a plan is in
  if it doesn't say, which is what this page is about. hark neither shows nor changes a plan in one that it doesn't
  know. Never set it by hand.

- **Files are sharded by id, never by meaning.** An item's directory is its bucket: the first three of its id's
  five digits, so `T0A3F1` is in `tasks/0A3/`. Each bucket holds 256 ids, so no directory grows past a few hundred
  files, which keeps git's trees small and GitHub's file browser usable; a full bucket never changes again except
  where someone edits an item in it. Grouping lives in each file's metadata, not in directories, so a file never
  moves for a change of status or parent, and every link to it stays valid. Links between items are relative paths:
  the file name within a bucket, `../0A4/...` across buckets.
- **Nothing about branches is written in the plan.** Branches are local, short-lived, and named as their authors like,
  so which items a branch is for is worked out from git each time: an id in the branch's name, a trailer on a commit of
  its own (one not on the main branch), a link made with `hark branch link`, which stays in that clone, or the item's
  status, if the branch's own commits set it, which also settles whether the branch has started the item. The
  answers are cached in `.git/hark/`, which is never committed.
- **Large plans load through a store.** From about 500 items, what each file says is kept in one file in `.git/hark/`,
  per clone and worktree, never committed, and only files that changed since are read again. How items relate is worked
  out each time, so every clone comes to the same answers. The files stay the truth: the store can be behind but never
  wrong, starts over on any doubt, and deleting it costs one slow load. `hark index` brings it up to date; the git
  hooks run that in the background after a pull, a rebase, or a checkout, so the first command after one doesn't wait.
- **Archived items live in `archive/`.** They are listed but never read, so they cost nothing to load and appear in no
  view, while their ids stay taken. A whole top-level tree can be archived when everything in it is done or dropped
  and nothing open requires anything in it. Open work must never depend on the archive; finished work may.
  `hark archive` moves such trees and rewrites every link to them in any plan file, the index included.
  `hark unarchive` brings an item back with its whole tree.
- **A plan is only its own files.** A symlink at `.plan/` or anywhere in it is an error, and is never read or written
  through: a clone brings along whatever symlinks its author made, and one could lead to any file of yours. So is a
  title with a control character in it, which a terminal would act on.
- **The index is prose.** `.plan/README.md` explains the order of the milestones, the judgement calls behind it, and the
  open decisions and risks, with links. It does not list every item: `hark list` prints that, worked out from the
  files.

## Kinds of item

| Kind        | What it is                                     | Finished when                                         |
|-------------|------------------------------------------------|-------------------------------------------------------|
| `task`      | Work to do.                                    | It is `done`.                                         |
| `milestone` | A goal with an exit test.                      | It is `done`, which needs every one of its children finished. |
| `decision`  | A question that someone has to answer.         | It is `done`, meaning decided, with the answer under `## Outcome`. |

All three kinds share one id sequence, one file layout, and the same relations. `kind` is for what the tool must treat
differently: only a task is ever "ready" to pick up, a milestone marks a goal with an exit test, and a decision is
listed apart as owed by a person. Whether an item has children is not a kind. A task with children is a task that has
been broken down.

## Identity

- **An id is the plan's prefix and five hex digits,** written in capitals: `T0A3F1`. The prefix is `T` unless
  `id_prefix` in `config.yml` says otherwise: one to three capital letters, and a hyphen if wanted, which is then part
  of every id (`ACE-` gives `ACE-0A3F1`). Choose it when the plan starts: once the plan has ids, it can't change, and
  `check` reports any file that uses another. A prefix of hex letters without a hyphen (`ACE0A3F1`) reads like a git
  hash, and is warned about while it can still be chosen.
- **Five digits are a million ids.** Past `FFFFF`, ids grow a digit rather than run out, and still sort in order.
- **Ids are read generously.** Commands, commit trailers, and searches take an id in any case, with or without the
  prefix's hyphen: `t0a3f1` and `ACE0A3F1` find their item. They are always written in capitals.
- **Ids come from one sequence.** A new item takes the highest id in use plus one, archived ids included, wherever it
  falls in the order. Ids are never reused, not even for a dropped item.
- **The filename is the id, a few random letters and digits, and words from the title:** `T00004-b7-download-queue.md`.
  The words are lowercase letters, digits, and hyphens, taken from the title when the file is created, accented letters
  made plain (`März` gives `marz`); a title with no Latin letters or digits gives `task`.
- **Leave the random part alone.** Two people who each add an item before seeing the other's give both the same id. If
  the titles are the same too, the names would be, and git would merge two items into one file. The random part keeps
  them two files, so that hark can give one another id. It means nothing else, and nothing reads it. `random_length` in
  `config.yml` is how long it is: 2 unless it says otherwise, up to 8, and 0 for none, and no such protection. Names
  with none, or one of another length, are fine side by side, so it can be changed at any time.
- **A filename never changes.** If the title changes later, the name stays as it was. Every link names the file, so
  renaming it would break them.
- **Except when ids collide.** Two branches can each create the next id. When they meet, one item must move: the one
  on a remote branch keeps its id, and the other takes the next free one. `hark renumber`, which the git hooks run
  for you, renames that file and updates every `requires`, `parent`, link, and mention of it. A link names the file, so
  it is never ambiguous. Any other reference to the shared id is attributed by which side wrote it.

## A task file

```markdown
---
id: T00004
title: Download queue, with retries
kind: task
status: todo
parent: T00001
labels: [offline, net]
requires:
  - T00003
estimate: {total: 3d, remaining: 1d4h}
due: 2027-02-26
---

# T00004: Download queue, with retries

What the task is, in a paragraph or two.

## Scope
## Out of scope
## Done when
## Notes

## Links

- Requires: [T00003: Episode store](T00003-episode-store.md)
- Design: [Downloads](../../../docs/design.md#downloads)
```

### Frontmatter

| Field      | Required | Value                                                                       |
|------------|----------|-----------------------------------------------------------------------------|
| `id`       | Yes      | The item's id. It must match the filename.                                  |
| `title`    | Yes      | One line.                                                                   |
| `kind`     | Yes      | `task`, `milestone`, or `decision`.                                         |
| `status`   | Yes      | `todo`, `in-progress`, `handed-off` (tasks only), `done`, or `dropped`.     |
| `parent`   | No       | The id of the item this one is part of. See [The tree](#the-tree).          |
| `labels`   | No       | A list of topic names: `[offline, net]`. Lowercase, hyphens for spaces.      |
| `owner`    | No       | The handle of who answers for it. See [People](#people).                    |
| `assignees`| No       | Handles of who is doing it, `[zach, ana]`, or a team's name: `[qa]`.        |
| `watchers` | No       | Handles of who wants to hear about it.                                      |
| `teams`    | No       | The teams that have it: `[ux.mobile, ads]`. See [Teams](#teams). |
| `requires` | No       | What must be over before this one can be done: ids, events, links, and holds. See [What an item waits for](#what-an-item-waits-for). |
| `duplicate`| No       | The id of the item this one says again. See below.                          |
| `impact`   | No       | How much it matters: `XS`, `S`, `M`, `L`, or `XL`. See [Blocked, ready, and order](#blocked-ready-and-order). |
| `estimate` | No       | `{total: <duration>, remaining: <duration>}`. See [Estimates](#estimates).  |
| `due`      | No       | A date, `YYYY-MM-DD`. See [Due dates](#due-dates).                          |
| `started`  | No       | The date the item went `in-progress`. Written by `hark status`.           |
| `finished` | No       | The date the item went `done`. Written by `hark status`.                  |

The frontmatter is YAML, between two lines of `---`. A value is the text that's written: `title: 404`,
`labels: [on, 2027]`, and a handle of `007` mean just that, quoted or not. Only `null`, `~`, and nothing at all mean
nothing. `estimate` is a mapping written on one line, and `due`, `started`, and `finished` are dates like `2027-02-26`.
Quote a title that contains `: ` or ` #`, or starts with a character YAML treats specially. hark quotes what needs
it, and what another program that reads YAML would take for a number, a date, or a switch.

Every field but `requires` fits on one line, so a change to one is a one-line diff. `requires` has a line for each
entry, and for each part of an event, a link, or a hold, so that branches that change different ones can be merged.
`[a, b]` and `{a: b}` are read there too, and hark writes them out over lines, comments and all, in any file it reads:
it says so, and the files are yours to commit. It leaves them for a later read in a dry run, while something else is
changing the plan, and while git is in the middle of a merge, a rebase, or the like.

`started` and `finished` record what happened, so that estimates can be compared with it. `hark status` keeps them:
`in-progress` sets `started` unless it is already set, `done` sets `finished`, going back to `in-progress` clears
`finished`, and going back to `todo` clears both. Dropping an item leaves them as they were; one that's `done` has to go
back to `todo` before it can be dropped. Set them by hand only to correct them.

`handed-off` is for work whose last part is done, and whose next part someone else has and hasn't started, such as a
review. Its `assignees` are exactly those who have it now, at least one; those who had it are added to `watchers`.
`started` and `estimate` stay as they were, but for a `remaining` that's given. `hark status handed-off` also adds a
line to the item's `## Handoffs`, made if it's missing: the day, from whom, to whom, and why, if it's said:

```markdown
## Handoffs

- 2026-12-18  → carla
- 2026-12-19  carla → uma: breaks on Safari
```

The last line that names whoever has it now says since when. If there's none, it's since the commit that handed it off,
as "at least". Nothing else is worked out from them, so they may be changed as any text may.

`duplicate` is on an item that was dropped because another covers it: `hark drop --duplicate-of T00001 T00002` drops
T00002, writes `duplicate: T00001` in it, and points whatever required T00002 at T00001. Setting its status again takes
the field away.

### Body

- **The first heading is `# <id>: <title>`.**
- **The sections are a convention, not a rule.** Leave out any that would be empty.
- **`## Links` comes last.** Its `- Requires:` item repeats the `requires` field as clickable links, and must list
  exactly the same ids. A long item may wrap onto indented lines. Other link items are free-form: design sections,
  related items, prior art.
- **Derived relations are never written down.** Nothing in a file lists the items it blocks, or its children.
  `hark show` works those out. Writing them by hand would give two copies of one fact, which would drift apart.

## The tree

`parent` places an item inside another, which makes a tree of any depth. It records what something is part of. What
has to happen first is a separate structure, `requires`. The tree is for grouping, and the requirements are for order.

| An item of kind | May have as its parent    |
|-----------------|---------------------------|
| `milestone`     | A milestone or a decision |
| `task`          | A milestone, a task, or a decision |
| `decision`      | A milestone, a task, or a decision |

A milestone cannot sit under a task: a goal inside a piece of work reads backwards. A decision isn't work, so anything
may sit under one, and it only groups what's there: the work that waits for the answer, the research that gives it, or
the questions that follow. Which is which, `requires` says, as everywhere else.

- **`parent` is the only record of membership.** An item's body may mention its children in prose, but it is never
  the list of them.
- **A parent cannot be `done` while any of its children is open,** but for a decision, which may be settled whenever
  its answer is known.
- **Nothing can be `done` while something it requires is open.** Only the item that lists a requirement is held to
  it: nothing passes down the tree, so what's under that item doesn't wait for it.
- **Decisions are not work.** Settling one finishes no work, so a parent's progress counts its work and its decisions
  apart, and a parent whose only finished children are decisions has work still to do.
- **A milestone's body holds the goal, the exit test under `## Done when`, and the judgement about order:** which child
  to start with and why, where an order is preferred but not required. A milestone is `done` only when its exit test
  passes, and that is set by hand.

## Decisions

A decision is a file with `kind: decision`. It records a question that someone has to answer, so that the question is
tracked without blocking anything that does not need the answer.

- **Its body is the question, then `## Options`, `## Recommendation`, and `## Outcome`.** The outcome stays empty until
  the question is settled.
- **An item that cannot be done without the answer lists the decision in `requires`,** wherever it sits, under the
  decision or not. Nothing else waits for it. That is what lets a decision be deferred.
- **`done` means decided.** It needs the answer under `## Outcome`.

## People

People are defined once, in `.plan/people.yml`, under short handles. Items name them by handle, never by email:
people have several addresses, and change them.

```yaml
zach:
  name: Zach Marcantel
  emails: [zach@work.example, 12345+zach@users.noreply.github.com]
  username: {github: zmarcantel, slack: zach.m}
ana:
  name: Ana Silva
  work:
    days: [mon, tue]
    hours_per_day: 6
  away:
    - 2027-03-01..2027-03-12
    - 2027-05-14
sam:
  name: Sam Okoye
  left: 2027-01-29
```

- **A handle** is lowercase letters, digits, `-`, and `_`. `me` is reserved: in commands and searches it means
  whoever is running hark.
- **Emails are only for recognising people.** "Me" is whoever git's `user.email` belongs to, or the handle in the
  `HARK_ME` environment variable. An email belongs to one person.
- **A `username` is what they're called in other software**, and only helps to find them: typing one where the terminal
  UI suggests people offers whose it is. It's one name (`username: zmarcantel`), or one for each service, whatever you
  call the services. The same name can't be two people's on one service, and a name with no service can't be anyone
  else's at all. Items never name anyone by it.
- **An item involves people in four ways:** its `owner` answers for it, its `assignees` do it, its `watchers` follow
  it, and its body can mention anyone as `@handle`. A mention inside code, or in an email address, isn't one.
- **`work` is when they work,** if it isn't as the project does: `days`, `hours_per_day`, or both, as `work` in
  `config.yml` has them. An estimate means the same whoever does it: `1d` is still the project's day.
- **`away` is days they don't work:** each a day, or a first and a last day with `..` between, both included, on a line
  of its own. It doesn't say why.
- **`left` is their last day.** They stay in the file, since finished work and old commits name them. After it they're
  given no work, by the schedule or by a command, and open work that's only theirs is as if nobody had it.
- **The file is optional** until an item names someone.

## Teams

Teams are defined once, in `.plan/teams.yml`, each by its whole name:

```yaml
ux:
  leads:
    - dana
ux.mobile:
  members:
    - lee
    - kim
ads:
  members:
    - ana
  was:
    - growth
```

- **A name is one or more words with dots between,** each written as a handle is. `ux.mobile` is in `ux`, which has to
  be in the file too. `none`, `any`, and `me` can't be teams, nor can a handle in `people.yml`.
- **`members` do the work, and `leads` answer for it.** Both are handles from `people.yml`. Someone can be in several
  teams, and can both lead one and be a member of it. A team may have nobody.
- **`was` is what a team used to be called.** An item that has an old name means the team that has it now, so renaming a
  team, or merging two, changes no item. It goes for what was below it too: if `design` was `ux`, then `ux.mobile` means
  `design.mobile`.
- **An item's teams** are its own `teams`; or else those of the nearest item above that has some; or else the teams that
  its assignees are members of. Only the first is written down, and `hark show` says where they came from.
- **The file is optional** until an item has `teams`.

## Relations

There are two relations, and each is stored on one side only.

| Relation   | Stored on       | Its reverse, computed                 |
|------------|-----------------|---------------------------------------|
| `parent`   | The child       | An item's children                    |
| `requires` | The dependent   | What an item blocks                   |

### `requires` means a hard requirement

`requires` says what must be finished before an item can be: its terminal status waits for theirs. Read the other way,
each of those blocks it. A milestone "Mobile app" that requires "Mobile UI design" can't be done until the design is;
the design blocks the milestone. That is the whole of it: a requirement holds back only the item that lists it, never
what's under that item, so the work in "Mobile app" can be done in any order the work's own requirements allow.

A preference ("do the queue early to shake out the store") is not a requirement. It goes in prose in the parent or
the index, where a person decides it. If a preference were stored as a requirement, "blocked" would stop meaning
blocked.

Requiring a `dropped` item is an error. Remove the requirement, or point it at whatever replaced the item. Requiring
your own ancestor is an error too, since a parent can't be done before its children, and so is requiring your own
descendant, which says nothing more. A decision is the exception both ways, since it only groups what's under it.

### What an item waits for

An entry of `requires` is an id, or a mapping with one key, its kind. Both can be in one list:

```yaml
requires:
  - T00005
  - event:
      what: "supplier delivers"
      expected: 2027-03-03
  - link:
      url: https://github.com/acme/parser/pull/1234
      what: "streaming support"
      expected: 2027-03-03
  - hold:
      why: "embargo"
      until: 2027-03-03
  - hold:
      why: "waiting on budget"
      review: 2027-02-01
```

| Entry   | For                              | Must have | May have          |
|---------|----------------------------------|-----------|-------------------|
| an id   | something in the plan            |           |                   |
| `event` | something outside the plan       | `what`    | `expected`        |
| `link`  | something at an address          | `url`     | `what`, `expected`|
| `hold`  | we're choosing not to do it yet  | `why`     | `until`, `review` |

`what` and `why` are one line of text: quote it, since a colon in it could otherwise end it. `url` is a whole address,
which starts with `https://` and has no name or password in it, and is what a link is known by. The rest are dates. An
item is always written as its id alone, and only ids are in the body's `- Requires:` line. An item with an event, a
link, or a hold isn't ready and can't be done, though it may be started and worked on.

- **An event ends when someone takes it out,** and never by itself: a day that passes doesn't make it have happened. One
  that hasn't come by the day after `expected` is late, and is shown as what's overdue is.
- **A link is as an event is** in all of this, to whatever is at the address: an issue in another project, a parcel, an
  application. Nothing is looked up there. The file always has the whole address, though it can be typed and is shown
  as a site has it. See [Sites](#sites).
- **A hold ends on `until`,** the first day that work may go on, or when someone takes it out. `review` is only a day to
  look at it again, when its owner's `standup` says so.
- **A hold is on everything under the item too,** at any depth, and an event isn't. Nothing is written on what's under
  it. Work under a hold may still be finished.
- **A backlog is an item on hold with no `until`, and what's under it,** whatever it's called. Nothing else marks one.
- **Likely dates count both.** Work goes on from a hold's `until`, or from the working day after an event's `expected`;
  a late event is taken to come today. An event on a milestone delays the milestone and not the work under it. Without a
  day to go by there's no likely date, nor for anything that requires the item or has it open under it, but for a
  decision above it. What's held takes nobody's time.

An entry that can't be read is kept as it's written, `check` fails and names it, and its item waits.

### Sites

A link can be typed short, as `site:what`, for each site that the plan knows. `github`, `gitlab`, and `codeberg` are
always there, and `sites` in `.plan/config.yml` names others:

```yaml
sites:
  ups:                  # ups:1Z999AA10123456784
    url: https://www.ups.com/track?tracknum={parcel}
  permits:              # permits:ca/oakland#B-2291
    url: https://permits.example.gov/{state}/{city}/applications/{permit}
    shorthand: "{state}/{city}#{permit}"
  forge:                # forge:acme/parser#pr/12
    url:
      issue: https://forge.example.com/{repo}/issues/{number}
      pr: https://forge.example.com/{repo}/pulls/{number}
  work:                 # work:acme/parser#12
    service: github
    url: https://github.example.com
  parser:               # parser:12
    service: github
    repo: acme/parser
default_site: parser    # so 12 alone is parser:12
```

- **`url`** has a name in braces for each value that's typed. The names are yours; one may be there more than once, and
  has the same value each time. With several kinds of address, each has a word, which is typed before the last value.
- **`shorthand`** says how the values are typed: each name once, in any order, with one `/`, `#`, or `:` between two.
  Quote it. A value can't have a separator in it that's beside it there: in `{repo}#{number}`, a repo can have a `/`.
  Without it, two values have a `#` between them, in the address's order. Three or more need one.
- **`service`** has the addresses of what a site runs, and `url` is then only where it is: `github`, `gitlab`,
  `forgejo`, or `jira`. `repo` is for a site that's one repository. On GitHub and Forgejo an issue and a pull request
  never have the same number, so `#12` is either, and `#pr/12` says which. On GitLab it has to be `#issue/12` or
  `#mr/12`.

An address is shown short if a site has it, and what's shown would be read back as that very address. Changing `sites`
never changes what an item waits for.

### Blocked, ready, and order

- **Blocked:** a `todo` item that requires something not finished, or waits for an event, a link, or a hold. An item
  already in progress isn't listed as blocked, but still can't be done until what it requires is. A `todo` item under
  one that's on hold is blocked too.
- **Ready:** a `todo` task that is not blocked and has no open children. A task with open children is never ready
  itself; its children are. Milestones and decisions are never "ready". `next` lists open decisions in a section of
  their own, with how many items each one holds up.
- **Order:** a topological sort of every item, following requirements. A parent comes after all of its descendants, but
  for a decision. Where nothing forces an order, the greater `impact` comes first; then, of two with the same, the one
  with less left of its estimate; then the order the items were created in stands. An item with no impact counts as
  `M`, and comes after those that say so and have an estimate. What requires what always decides first, so a plan with
  no impacts is in the order of its ids.
- **What to start next** is another order, which `hark next` gives. An item's *gravity* is the greatest impact among
  itself and all that waits for it, directly or further along, then half as much of the next greatest, a quarter of the
  one after, and so on, where each impact is worth twice the one below. So one big thing gives all its weight, and many
  small ones never add up to the next size. What's early,
  under a milestone that waits for another, comes last, and what's part of something in progress first. Otherwise
  gravity decides, then what's due soonest, then what has the least left.
- **Sibling order:** among the children of one parent, or among the items with no parent, A comes before B when
  anything in B's subtree requires anything in A's. Ties are broken likewise. Siblings whose subtrees require each other
  both ways are allowed, and keep id order. `list` shows the tree in this order.
- **Impact is an item's own.** A milestone may have one, and it says nothing of what's under it: much of what makes up
  a great thing is small.

## Estimates

```yaml
estimate: {total: 3d}
estimate: {total: 3d, remaining: 1d4h}
```

An estimate is how much work an item is believed to take, and how much of that is believed to be left.

- **`total` is required, and more than zero. `remaining` is optional,** and defaults to `total`.
- **A `done` item has nothing remaining,** whatever `remaining` says, so finishing an item never needs a second edit.
  A `dropped` item counts for nothing.
- **`remaining` may exceed `total`.** That means the work has outgrown its estimate. It is allowed, and every view
  shows it in a warning style.

### Durations

A duration is weeks, then days, then hours, each part optional but at least one present: `2w`, `3d`, `1d4h`, `1.5d`,
`1w2d`, `6h`. Each part is a number with an optional decimal, followed by its unit. The units must appear in that
order, so `4h1d` is an error, as is a bare number with no unit.

| Unit | Means                    |
|------|--------------------------|
| `h`  | An hour of work.         |
| `d`  | A working day, 8 hours.  |
| `w`  | A working week, 5 days.  |

When hark writes a duration, it uses the largest units first, with whole numbers where it can: twelve hours is
written `1d4h`, not `1.5d`. A duration it did not change is left exactly as written.

### Roll-up

An item with children has a roll-up: the sum of its live children's figures. Each child is counted by its own roll-up
if that includes any estimate, and by its own estimate otherwise. Dropped children count for nothing. A child with
neither counts as unestimated while it's open, and the roll-up reports how many such children there are, rather than
guessing their size. An open decision with no estimate is counted on its own, as a decision: it has no size, only an
answer.

A parent may also carry an estimate of its own: a rough size, set before it was broken down. When its children have
estimates, the roll-up is the figure used for scheduling, and the parent's own estimate is shown beside it, so the
drift from the first guess stays visible.

## Due dates

```yaml
due: 2027-02-26
```

- **A due date is inherited downward.** An item's effective due date is the earliest of its own and every ancestor's.
- **Scheduling counts working days only,** Monday to Friday unless `work.days` says otherwise, but for the days that
  someone has of their own. A due date on another day counts as the working day before it.
  Holidays are not modelled.
- **Scheduling goes by what `hark next` puts first.** Work in progress is finished first. Then, of what can start,
  whoever is free takes what `next` has at the top, whichever milestone it's under, but for `next` putting the
  asker's own first. What was early isn't any more once the milestone before it is likely done.
- **Scheduling follows who has the work.** Nobody does two things at once. What several people have goes to whichever of
  them is free first, and what nobody has to whoever is: of several, to who would have it done the soonest. But
  someone with work of their own to begin leaves what nobody has to another who may do it, if that one will be
  through their own sooner. A decision takes its owner's time, unless it's assigned to
  someone. `gantt.workers` is how many people there are: `assigned`, unless it's set, for as many as have open work or
  are members of a team, or one.
- **A team's work stays with the team.** What it has and nobody does goes to one of its members, or of a team below it.
  Each does their own team's first, then a level up at a time, but for what would be late by then. Leads aren't given
  work for leading. With nobody there to do it there's no likely date, nor for anything that requires it.
- **An item is at risk** when that schedule puts its finish after its effective due date, and **overdue** when it is
  open and its effective due date has passed. Views show both in a warning style. What has a due date and no likely date
  is at risk, but for what's on hold with no `until`: that's neither at risk nor overdue.

A date may be quoted or not, and has to be in that form.

## Validity

`hark check` reports these as errors and exits non-zero.

- A symlink at `.plan/` or in it, or a title with a control character or more than one line.
- A file in `tasks/` or `archive/` that isn't a task file in its bucket: a stray file, a file in the wrong bucket,
  or one straight in `tasks/`.
- A file whose prefix isn't the plan's `id_prefix`: the prefix was changed after ids were made.
- Missing or malformed frontmatter, text that isn't UTF-8, a missing required field, an empty title, or a value of the
  wrong type.
- A field or a setting that's one slip from the name of one there is: a letter added, missing, or wrong, two swapped, or
  the wrong case. `asignees` is one. See below.
- An `id` that does not match the filename, or two files with one id.
- A `kind` or `status` outside the allowed values.
- A `parent` that does not exist, a parent of a kind the table in [The tree](#the-tree) does not allow, or a cycle of
  parents.
- A `requires` entry that does not exist, names the file itself, names an ancestor or a descendant, or names a
  `dropped` item.
- A `requires` entry that isn't an id or a wait: a kind that isn't `event`, `link`, or `hold`, no kind or two, no
  `what`, `url`, or `why`, an address that isn't one, a date that isn't real, a key with no value, or the same wait
  twice. The rest of the plan can still be read.
- A `duplicate` that does not exist, or names the file itself.
- A cycle in the requirements.
- A parent marked `done` while one of its children is still open.
- An item marked `done` while something it requires is still open, or with an event, a link, or a hold left on it. A
  hold with `until` is only a warning.
- A decision marked `done` with an empty `## Outcome`.
- An `estimate` that is not a mapping, has keys other than `total` and `remaining`, lacks `total`, has a duration that
  does not parse or is longer than a hundred years of work, or has a `total` of zero.
- A `due`, `started`, or `finished` that is not a real date in the form `YYYY-MM-DD`.
- A `- Requires:` item in `## Links` that does not list exactly the ids in `requires`. A file with `requires` needs the
  item; a file without it must not have one.
- A link to an item file that does not exist, in an item or in `.plan/README.md`.
- An `owner`, `assignees`, or `watchers` entry naming someone who isn't in `people.yml`, or used with no `people.yml`.
  In `assignees`, a team in `teams.yml` will do.
- An item that's `handed-off` and isn't a task, or is assigned to nobody.
- A `teams` entry that isn't in `teams.yml`, by its name or an old one, or used with no `teams.yml`.
- In `teams.yml`: a name that isn't one, or is also a person's handle, a team whose parent isn't there, a member or a
  lead who isn't in `people.yml`, or a name in `was` that's another team's, now or before.
- In `people.yml`: a `work` that `config.yml` couldn't have, an `away` or a `left` that isn't a real date, or a range
  that ends before it starts.
- In `people.yml`: a handle that isn't one, `me` as a handle, or an email or a username that belongs to two people.
- A setting in `config.yml` with a value it can't have, or that belongs in a personal file.

An error stops every command but `check` and those that change the plan, with four exceptions, which `check` fails for
while the rest goes on: a slip in a name, a setting that's wrong, what's wrong with an event, a link, or a hold, and
what's wrong with teams, or with `work`, `away`, or `left`. A wrong `id_prefix` does stop it, since no id can be read
without the right one. A `format` it doesn't know stops every command, and settings that can't be read stop every
change, since they could say so.

It reports these as warnings.

- A field or a setting it doesn't know, in an item, `people.yml`, `teams.yml`, or `config.yml`, that isn't a slip for
  one it does. A newer hark may have written it, so it's left out of every view, and kept by every change.
- An item in progress that nothing has touched for `stale_days`: no commit mentions it or changes its file.
- An item in progress under one that was on hold already, with no day given, when it was started: it's in a backlog.
- An open item whose branch has merged: is it done? Not once a newer branch is for it, or a later commit names it.
- A `done` item whose finishing commits were all reverted.
- An open item with a team from above, when none of its assignees is in that team or one below it.
- An open item whose owner or assignee has left.
- A label that isn't lowercase, or has spaces in it.
- An `@handle` mention of someone who isn't in `people.yml`. Without a `people.yml`, mentions aren't checked.
- The first heading does not match `# <id>: <title>`.
- A milestone with no children that is not `todo` or `dropped`. A `todo` milestone with no children is one not broken
  down yet, which is normal for milestones further out. Its body lists what it will hold, in prose.
- A parent whose children are all finished, but which is not `done`.
- A `duplicate` on an item that isn't `dropped`.
- A `started` date on a `todo` item, a `finished` date on an open item, or a `finished` date before `started`.
- An item whose own due date is later than its parent's effective due date. It cannot be met as written, since the
  parent cannot finish before it.
- A link to a Markdown document other than an item, such as a design doc, whose file does not exist, or whose
  `#anchor` names no heading in it. Anchors follow GitHub's rules: lower case, punctuation dropped, spaces as hyphens,
  and `-1`, `-2` … on repeated headings.
