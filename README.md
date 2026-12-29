<p align="center">
  <img src="https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/banner.svg" alt="hark: your project's plan, in your repository" width="100%">
</p>

<p align="center">
  <a href="https://github.com/zmarcantel/hark/actions/workflows/test.yml"><img src="https://github.com/zmarcantel/hark/actions/workflows/test.yml/badge.svg" alt="tests"></a>
  <a href="https://github.com/zmarcantel/hark/blob/main/LICENSE.md"><img src="https://img.shields.io/badge/license-FSL--1.1--MIT-f9b45b" alt="License: FSL-1.1-MIT"></a>
  <a href="https://pypi.org/project/hark-tasks/"><img src="https://img.shields.io/pypi/v/hark-tasks?color=5fc8d8" alt="PyPI"></a>
  <img src="https://img.shields.io/badge/macOS%20%C2%B7%20Linux%20%C2%B7%20Windows-a97ef0" alt="macOS, Linux, and Windows">
</p>

**hark keeps a project's plan inside its repository**, as one Markdown file per task, milestone, and decision under
`.plan/`. The plan is branched, reviewed, and merged with the code it describes, and it reads fine on GitHub. The
`hark` command works out everything that isn't written down: what's ready, what's blocked and by what, what's due or
at risk, who's doing what, and what has gone stale. It also checks that the plan stays consistent.

People use it from the command line or a terminal UI. Coding agents use it through a skill that teaches them the
same commands and the rules that keep a plan trustworthy. There's no server, no account, and nothing to sync.

<p align="center"><img src="https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tour-start.gif" alt="hark init starts a plan, hark new adds two tasks, one requires the other, and a commit that says Fixes: T1 finishes the first, so the second is next"></p>

## Why hark

- **The plan lives with the code.** A branch carries its plan changes, a pull request shows them in its diff, and
  `git log` is the plan's history. There's no tracker elsewhere to keep in step.
- **Plain files, one per item.** Readable anywhere Markdown is. One file per item keeps merges clean, and each file
  holds the item's reasoning, not just its title.
- **Relations are written once.** An item names its `parent` and what it `requires`. hark derives the rest:
  children, what each item blocks, the order, roll-ups of estimates, and due dates passed down. Nothing hand-kept can
  drift.
- **Checked like code.** `hark check` catches dangling references, cycles, and impossible statuses or dates. A change
  that would make the plan worse is refused and writes nothing, and the git hooks refuse commits that would break it.
- **Your commits move the plan.** A `Fixes: T00012` trailer marks an item done as you commit. `hark standup` and
  `hark since` turn the history into status reports, and `hark catchup` says what happened while you were away. Both
  the standup and catch-up are pages in the terminal UI too.
- **A page for everyone else.** `hark report -o status.html` says where the plan stands, for clients and managers who
  won't install anything: what's done, what's late and why, and which dates moved. Names and notes stay out of it.
- **It sees what others have begun.** Work that's started on a branch, or on a main you've fetched and not merged, isn't
  offered to anyone else, and `hark next` lists the questions that only a branch asks. A stranger's branch is a hint, and
  holds nothing up.
- **Merges put themselves right.** Two people can change one item, or both make "the next" one, on two branches. With
  the git hooks, items merge field by field, one of two that share an id gets another, and every link follows it.
- **Dates that know who's here.** Likely dates come from estimates, what waits for what, and when each person works or
  is away. When one moves, `hark forecast --since` says why: whose leave, which new work, or whose late delivery.
- **From one person to many teams.** Leave out everything you don't need: people, estimates, dates. When you need them,
  teams can hold other teams, `--deep` shows a team with all that are in it, and `hark workload` shows who has too much.
- **Agents are first-class users.** The skill tells an agent when to look at the plan and how to change it: which
  questions are decisions for a person, why a preference isn't a requirement, and never to mark your decisions done
  for you.
- **It's fast.** One program, written in Rust. On a plan of 30,000 items, on an Apple M5 Pro, `hark next` answers in 0.5
  seconds the first time and 0.2 after that, and `hark check` in 0.3 and 0.1. [Here's how that's measured](docs/speed.md),
  on histories of over a million commits too, and how to do it yourself.

## A look around

`hark` on its own opens the terminal UI. Its views share one search, edits happen in place, and it follows the
files as you or an agent change them:

<p align="center"><img src="https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tour-look.gif" alt="The terminal UI: the whole plan as a tree, a search, an item's page, an edit of its body with vim's keys, and the item finished, which makes the next one ready"></p>

`?` lists every key, and `ctrl+p` every command. A few to start with: `/` searches every view, `:` and an id goes to an
item, `n` makes a new one, `s` sets its status, `u` undoes your last change (on an item's page, the last one to that
item), `e` edits its body, with vim's keys [if you like](docs/guide/settings.md), and `E` opens the file in your own
editor. `b` makes a branch for an item and goes to it.

The tabs, `1` to `7`, are for what's looked at all day. What's looked at now and then is a page, by a letter after `g`:
`gc` says where you were and what happened since, `gs` is the standup, `gk` puts open work in steps by what has to come
first, and `gv` shows which parts of your design documents have items.

Up close:

| | |
|---|---|
| ![Outline](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tui-outline.svg) **Outline**: the whole tree, with roll-ups, and finished branches folded (`,` opens them) | ![Gantt](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tui-gantt.svg) **Gantt**: a schedule from estimates and requirements |
| ![Browse](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tui-browse.svg) **Browse**: search with facets | ![An item](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tui-item.svg) **An item**: its body, what it unblocks, and its commits |
| ![Catch-up](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tui-catchup.svg) **Catch-up**: where you were, and what happened while you were away | ![Standup](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tui-standup.svg) **Standup**: what changed, and where things stand |

Give work an estimate, and hark works out when it's likely to be done, around people's days away and whatever you're
waiting on outside the plan, such as someone else's pull request:

<p align="center"><img src="https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tour-dates.gif" alt="A Gantt chart, a forecast that turns late when Ben is away, a wait on a GitHub issue that moves it again, and hark waiting, which lists it"></p>

Your coding agent works from the same plan. You talk to it as you would anyway, and it runs hark:

<p align="center"><img src="https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tour-agent.gif" alt="A conversation: asked what's next, the agent runs hark next and offers to take a task; it asks which format to keep, records the answer in the plan, and commits the finished work"></p>

For everyone who won't install hark, `hark report` writes a page to send them: one file that loads nothing from
anywhere, with no names in it unless you ask for them.

<p align="center"><img src="https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tour-report.gif" alt="hark report writes status.html: a page that says one of four milestones is likely late, by nine days, because someone's working days changed; then the same as Markdown, for an email"></p>

<details>
<summary>The whole page, which is light or dark as its reader's system is</summary>

<p align="center"><picture><source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/report-dark.png"><img src="https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/report-light.png" alt="A report: a sentence on what's late, each milestone with how much is done, when it's due and when it's likely done, the decisions to make, what's in progress, and what was finished in two weeks" width="800"></picture></p>

</details>

It can be Markdown, a CSV for a spreadsheet, or JSON too, say how things stood at a tag or a date, and have your
project's own title, logo, and colors, or a template of your own. The [guide](docs/guide/reports.md) has all of it.

On the command line, `hark next` lists what's in progress, what can start, and the decisions holding work up:

![hark next](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/cli-next.svg)

`hark show` gives one item: where it sits, what it waits on, what it unblocks, the commits that name it, and its
text:

![hark show](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/cli-show.svg)

`hark check` validates every file, and says what deserves a look, like work nobody has touched in two weeks:

![hark check](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/cli-check.svg)

## Install

hark is one program with no dependencies but [git](https://git-scm.com). It's published to PyPI as a wheel for each
platform, so any Python package tool installs it, and no Python runs once it's there.

### The command

```sh
uv tool install hark-tasks          # or: pipx install hark-tasks
```

That puts `hark` on your `PATH`. The package is `hark-tasks`, since another project has the name `hark`, and
`uvx hark-tasks` runs the same program without installing it. Wheels are built for macOS (Apple silicon and Intel),
Linux (x86-64 and ARM, any distribution: the program is static), and Windows (x86-64 and ARM). The Windows builds are
untested: hark compiles for Windows, but nobody has run it there yet, so please report what you find.

### The skill, for Claude Code

```text
/plugin marketplace add zmarcantel/hark
/plugin install hark@hark
```

The skill runs the `hark` you've installed, if it's at least the version the skill was released with. It never runs one
from inside the repository, where a clone could have put its own. Otherwise it fetches its own copy from PyPI the first
time it's used: the version the skill names, checked against the sha256 the skill was released with before it runs, and
kept in `~/.cache/hark`. So it works without the step above, and with it, there's one hark.

As a session starts in a repository with a `.plan/`, the plugin runs `hark index` in the background, so a
[big plan](#big-plans) is ready when it's needed; the first time, that's when it fetches hark, from
`files.pythonhosted.org`. In any other repository it runs nothing of hark's. Nothing else is fetched or sent anywhere.

### From source

```sh
cargo install --locked hark-tasks
```

hark needs git 2.37 or later.

Optional: with [Graphviz](https://graphviz.org) or [mermaid-cli](https://github.com/mermaid-js/mermaid-cli),
`hark graph` draws SVG, PNG, and PDF; without them it writes Mermaid and DOT text.

### Upgrading

hark never looks for a new version by itself. The [releases](https://github.com/zmarcantel/hark/releases) say what's new
in each, and what to do when moving to it.

```sh
uv tool upgrade hark-tasks             # or: pipx upgrade hark-tasks, or: cargo install --locked hark-tasks
hark hooks install                     # in each clone with the hooks: a new version can add some
claude plugin marketplace update hark  # the skill, if you have it: what there is,
claude plugin update hark@hark         # and then the skill itself; restart Claude Code after
```

Claude Code can keep the skill up to date for you, but doesn't unless it's told to: in `/plugin`, under
**Marketplaces**, choose `hark` and turn on auto-update. The skill and the command needn't be the same version, since
the skill fetches its own copy when yours is too old for it.

People who share a plan needn't all upgrade at once: from 0.3.1, hark warns of a field that it doesn't know, leaves it
out, and keeps it in the file. Versions before that refuse the whole plan, so have everyone on 0.3.1 or later before the
plan uses anything newer.

Before anyone hands an item off, or assigns one to a team by `hark assign`, have everyone on 0.6 or later: an older
version can't read a plan with either in it, and says so. `hark assign --teams` is as it was. The `report` settings are safe: older versions warn of them and go on.

Before a plan uses teams, or says when people work, have everyone on 0.5 or later: older versions keep what they don't
know, but leave it out of likely dates, so theirs won't match yours.

Before an item waits for an event, a link, or a hold, have everyone on 0.4 or later: older versions can't show a plan
with one in it. Until then, they read it as before.

## Quick start

```sh
cd your-project
hark init                      # asks for an id prefix, and whether to install the git hooks
hark new "Listen offline" --milestone --due 2027-02-01
hark new "Download queue with retries" --parent T00001 --estimate 3d
hark new "Resume partial downloads" --parent T00001 --requires T00002 --estimate 2d
hark next                      # T00002 is ready; T00003 waits for it
hark status in-progress T00002
hark                           # the terminal UI
```

`hark --help` lists every command. Every command that changes the plan (`new`, `status`, `require`, `move`, `drop`,
`impact`, `estimate`, `due`, `label`, `owner`, `assign`, `watch`, `title`, `edit`, `archive`, and `renumber`) edits only
the lines it must, checks the whole plan, and writes nothing if the change would break it. Each takes `--dry-run`. Most
take several items, or `--where` and a query, such as `hark label add net --where 'in:T00028 is:open'`, as one change.
You can also edit the files by hand, and `hark check` will tell you if something's off.

`--format json` is there for scripts, and `--fields id,title,status` keeps the output to what you need.

## The format

Each item is a Markdown file with YAML front matter. This is `.plan/tasks/000/T00007-resume-partial-downloads.md`:

```markdown
---
id: T00007
title: Resume partial downloads
kind: task
status: todo
parent: T00005
requires:
  - T00006
labels: [offline]
estimate: {total: 2d}
owner: ben
assignees: [ben]
---

# T00007: Resume partial downloads

Use HTTP range requests to pick up where a download stopped; fall back to starting over when a host
ignores them.

## Links

- Requires: [T00006: Download queue with retries](T00006-download-queue-with-retries.md)
- Design: [Downloads](../../../docs/design.md#downloads)
```

- **Kinds.** A `task` is work to do, a `milestone` is a goal with a test for when it's met, and a `decision` is a
  question someone has to answer. Items nest to any depth through `parent`; what's under a decision is the work that
  answers it, and it can be settled whenever the answer is known.
- **Requires** means "can't be finished before": an item that requires another can't be done until that one is. Read
  the other way, the required item *blocks* it. Nothing passes down the tree.
- **Events, links, and holds** go in `requires` too.
  `hark require T00007 --event "supplier delivers" --expected 2027-03-03` waits for something outside the plan, and
  `hark require T00007 --link github:acme/parser#1234` for something at an address: an issue, a pull request, a parcel.
  `hark require T00001 --hold "waiting on budget"` pauses an item and all that's under it, until
  `hark unrequire T00001 --hold`. Likely dates count them all, and `hark waiting` lists them, with for how long and who
  to ask. [A backlog](docs/guide/waiting.md#the-backlog) is an item on hold with no day given, and what's under it.
- **Statuses** are `todo`, `in-progress`, `handed-off`, `done`, and `dropped`. An item is [handed
  off](docs/guide/people.md#handing-work-off) while whoever has the next part, such as a review, hasn't started it.
  "Ready" and "blocked" are never written down: hark works them out.
- **Ids** are a prefix and five hex digits, in buckets of 256 (`tasks/000/`, `tasks/001/`, and so on). When two branches
  add items with the same id, hark renumbers one after the merge or rebase, and every link follows it.
- **A file's name** is its id, two random letters or digits, and its first title: `T0002A-b7-retry-sync.md`. The name
  never changes, even when the title does. **Leave the random part in**: when two people make the same item at once,
  same id and same title, it's what keeps git from merging the two into one file. `random_length` in `.plan/config.yml`
  makes it longer, up to 8, or turns it off with 0.
- **People** are in `.plan/people.yml`, under short handles that items name them by. hark knows you by git's email.
  `username: {github: anas, slack: ana.r}` says what someone is called elsewhere, so that typing any of their names
  finds them. `work`, `away`, and `left` say when someone works, for the [likely dates](docs/guide/people.md).
- **Teams** are in `.plan/teams.yml`, one in another by name: `ux.mobile` is in `ux`. What's under an item has its
  teams.
- **`.plan/README.md`** is the plan's prose: the reasoning behind the order, which no field can hold.

The front matter holds the facts, and the body is yours. The `- Requires:` line and the heading are kept in step with
the front matter for you, so the file reads well on GitHub. The whole format is in
[skills/hark/references/format.md](skills/hark/references/format.md).

## Working with git

Install the hooks once in each clone:

```sh
hark hooks install
```

They give one of two items a new id when two branches each made "the next one", keep every reference meaning what it
meant, merge items field by field, mark an item done when a commit says `Fixes: T00012`, and refuse a commit or push
that would break the plan. What they write is inside `.git/`, and `hark hooks uninstall` takes it out again.

[Git](docs/guide/git.md), in the guide, has the rest: every trailer, merging where the hooks don't run, such as with
GitHub's merge button, and a workflow that checks the plan on CI.

## With coding agents

With the skill installed, ask in plain words: *"what should I work on next?"*, *"break T00007 into pieces"*, *"we
decided on app storage for T00009"*. The agent runs `hark next` and reads the milestone's reasoning before it
recommends anything. It records a decision only once you've made it, and it adds a requirement only when work truly
can't be finished without another piece. Any agent that can run shell commands can use `hark` the same way.
[skills/hark/SKILL.md](skills/hark/SKILL.md) is what the agent reads.

Several agents, terminals, and the TUI can change one plan at once. Each change waits its turn, behind a lock the
operating system keeps, and starts from what the last one left; it's made whole or not at all. A text editor or `sed`
doesn't wait for that lock, so while others are changing the plan, change it with `hark` only. `hark next --take` gives
each that asks the next item and claims it in one step, so no two begin the same one, in one folder or in several
worktrees. What someone else has already isn't started again unless you say `--force`.

## Big plans

A plan past about 500 items keeps a store in `.git/hark/`: what each file says, and an index of the words in them.
The hooks bring it up to date in the background after a pull or checkout, and `hark index` does it at once. The files
stay the truth: the store is thrown away and made again whenever it doesn't match them, and deleting `.git/hark/` is
always safe.

When a plan gets long, `hark archive` moves whole finished trees that open work doesn't need into `.plan/archive/`,
rewriting the links to them. `show` still finds them, and `unarchive` brings one back.

## Someone else's plan

It's safe to look at a plan you cloned: nothing in a repository gets hark to run a program, write outside `.plan/`
(or through a symlink anywhere), or send your terminal anything but text. The tests in
[safety.rs](crates/hark/tests/safety.rs) and [forged.rs](crates/hark/tests/forged.rs) hold it to that.

## The guide

- **[Settings](docs/guide/settings.md)**: every one there is, with examples, such as the tab the terminal UI opens on,
  the hours in a working day, and labels that an item has only one of. `hark config` shows what yours are now.
- **[Keys](docs/guide/keys.md)**: every key in the terminal UI, and how to change them.
- **[Searching](docs/guide/search.md)**: how to write a search, for `/` and `--where`.
- **[The body editor](docs/guide/editor.md)**: the one built in, which has a mode with vim's keys, or your own.
- **[Starting items your own way](docs/guide/templates.md)**: templates for new tasks, milestones, and decisions.
- **[People, teams, and dates](docs/guide/people.md)**: who does what and when they work, how likely dates are worked
  out, and what happened while you were away.
- **[Waiting, pausing, and the backlog](docs/guide/waiting.md)**: what holds work up besides other work, and where ideas
  go that aren't planned yet.
- **[Reports](docs/guide/reports.md)**: a page that says where the plan stands, for people without hark.
- **[Git](docs/guide/git.md)**: the hooks, trailers in commit messages, merging, and CI.

## Developing

hark is a Cargo workspace: `crates/hark-core` is everything about plans, `hark-files` is all that writes to a disk,
`hark-cli` and `hark-tui` are two ways to ask it, `crates/hark` is the program and its tests, and `crates/xtask` draws
the pictures above.
What comes next is in [.plan](.plan/README.md), which is hark's own plan: `cargo run -- next` lists it.
How to contribute, and how commit messages are written, is in [CONTRIBUTING.md](CONTRIBUTING.md).

The tasks are in the [Justfile](Justfile), and the tests run with [cargo-nextest](https://nexte.st):

```sh
just check           # lints, layout, doctests, and every test
just test            # the tests only; --release for a faster run of a slower build
just bench           # how long the core's work takes on plans of 1,000 and 10,000 items
just looks           # redraw the terminal UI's snapshots after changing how it looks, then read the diff
just media           # every picture in this README (needs python3, rsvg-convert, ffmpeg, and a Mac)
scripts/targets      # check that it compiles for macOS, Linux, and Windows, from any one of them
```

On macOS, the first run of each new test binary waits on a code-signing check. Add your terminal under System
Settings → Privacy & Security → Developer Tools, and keep Spotlight out of `target/`, so that they needn't.

## License

hark is released under the [Functional Source License, Version 1.1, MIT Future License](LICENSE.md) (FSL-1.1-MIT).
You may use, change, and share it for any purpose, at work included, except to offer a product or service that
competes with hark. Two years after each version is released, that version becomes available under the MIT license.
The libraries it's built from have licenses of their own, in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).
