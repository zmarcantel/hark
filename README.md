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
  `hark since` turn the history into status reports.
- **Agents are first-class users.** The skill tells an agent when to look at the plan and how to change it: which
  questions are decisions for a person, why a preference isn't a requirement, and never to mark your decisions done
  for you.
- **It's fast.** One program, written in Rust. On a plan of 30,000 items, on an Apple M4, `hark next` answers in 0.06
  seconds once its store is made, and in 0.3 the first time; `hark check` reads and checks every file in under a second.

## A look around

`hark next` lists what's in progress, what can start, and the decisions holding work up:

![hark next](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/cli-next.svg)

`hark show` gives one item: where it sits, what it waits on, what it unblocks, and the commits that touched it:

![hark show](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/cli-show.svg)

`hark check` validates every file, and says what deserves a look, like work nobody has touched in two weeks:

![hark check](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/cli-check.svg)

`hark` on its own opens the terminal UI. Its views share one search, edits happen in place, and it follows the
files as you or an agent change them:

<p align="center"><img src="https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tour.gif" alt="A tour of hark's terminal UI: For me, Now, Outline, search, Browse, Gantt, an item, one of its commits, vim's keys in the body editor, and a status change"></p>

`?` lists every key, and `ctrl+p` every command. A few to start with: `/` searches every view, `:` and an id goes to
an item, `n` makes a new one, `s` sets its status, `u` undoes your last change (on an item's page, the last one to
that item), `e` edits its body, with vim's keys [if you like](#settings), and `E` opens the file in your own editor.

Up close:

| | |
|---|---|
| ![Outline](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tui-outline.svg) **Outline**: the whole tree, with roll-ups, and finished branches folded (`,` opens them) | ![Gantt](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tui-gantt.svg) **Gantt**: a schedule from estimates and requirements |
| ![Browse](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tui-browse.svg) **Browse**: search with facets | ![An item](https://raw.githubusercontent.com/zmarcantel/hark/main/docs/images/tui-item.svg) **An item**: its body, what it unblocks, and its commits |

## Install

hark is one program with no dependencies but [git](https://git-scm.com). It's published to PyPI as a wheel for each
platform, so any Python package tool installs it, and no Python runs once it's there.

### The command

```sh
uv tool install hark-tasks          # or: pipx install hark-tasks
```

That puts `hark` on your `PATH`. The package is `hark-tasks`, since another project has the name `hark`, and
`uvx hark-tasks` runs the same program without installing it. Wheels are built for macOS (Apple silicon and Intel), Linux
(x86-64 and ARM, any distribution: the program is static), and Windows (x86-64 and ARM). The Windows builds are
untested: hark compiles for Windows, but nobody has run it there yet, so please report what you find.

### The skill, for Claude Code

```text
/plugin marketplace add zmarcantel/hark
/plugin install hark@hark
```

The skill runs the `hark` you've installed, if it's at least the version the skill was released with and compatible
with it: the same major version, or the same minor before 1.0. It never runs one from inside the repository, where a
clone could have put its own. Otherwise it fetches its own copy from PyPI the first time it's used: the version the
skill names, checked against the sha256 the skill was released with before it runs, and kept in `~/.cache/hark`. So it
works without the step above, and with it, there's one hark.

As a session starts in a repository with a `.plan/`, the plugin runs `hark index` in the background, so a
[big plan](#big-plans) is ready when it's needed; the first time, that's when it fetches hark, from
`files.pythonhosted.org`. In any other repository it runs nothing of hark's. Nothing else is fetched or sent anywhere.

### From source

```sh
cargo install --locked hark-tasks
```

Optional: with [Graphviz](https://graphviz.org) or [mermaid-cli](https://github.com/mermaid-js/mermaid-cli),
`hark graph` draws SVG, PNG, and PDF; without them it writes Mermaid and DOT text.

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
requires: [T00006]
labels: [offline]
estimate: 2d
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
- **Statuses** are `todo`, `in-progress`, `done`, and `dropped`. "Ready" and "blocked" are never written down: hark
  works them out.
- **Ids** are a prefix and five hex digits, in buckets of 256 (`tasks/000/`, `tasks/001/`, and so on). When two branches
  add items with the same id, hark renumbers one after the merge or rebase, and every link follows it.
- **A file's name** is its id, two random letters or digits, and its first title: `T0002A-b7-retry-sync.md`. The name
  never changes, even when the title does. **Leave the random part in**: when two people make the same item at once,
  same id and same title, it's what keeps git from merging the two into one file. `random_length` in `.plan/config.yml`
  makes it longer, up to 8, or turns it off with 0.
- **People** are in `.plan/people.yml`, under short handles that items name them by. hark knows you by git's email.
  `username: {github: anas, slack: ana.r}` says what someone is called elsewhere, so that typing any of their names
  finds them.
- **`.plan/README.md`** is the plan's prose: the reasoning behind the order, which no field can hold.

The front matter holds the facts, and the body is yours. The `- Requires:` line and the heading are kept in step with
the front matter for you, so the file reads well on GitHub. The whole format is in
[skills/hark/references/format.md](skills/hark/references/format.md).

## Working with git

Install the hooks once in each clone. Git never copies hooks, so each person, and each clone, needs their own; `init`
offers them for the clone it's run in, and `hark hooks uninstall` takes them out again.

```sh
hark hooks install
```

What they do:

- **Keep ids right.** Two branches can each make "the next item", T0002A, and both be fine alone. After a merge, pull,
  or rebase, the hooks give one of them a new id and fix every reference to it, inside the merge commit while it
  isn't pushed yet, so the history stays right.
- **Keep references right.** "Requires T0002A" means the item it meant on the branch that wrote it, even after that
  item has a new id.
- **Merge items field by field.** One person changes an item's status while another adds a label: no conflict. Where
  both change the same thing, git shows only that. Two branches that each made an item with the same id and title still
  have two, and one of them gets a new id. If they're the same work, `hark drop --duplicate-of T0002A T0002B` leaves it
  to one of them.
- **Act on commit messages.** `Fixes: T00012` in a commit marks the item done, in the same commit, and `Starts:`
  marks it in progress. `Verified: T00009` marks an item done too, but says that earlier commits did the work, and it
  has now been seen to hold: a CI run passed, say. `Verified: T00009 79c137a` names the commit that was checked, and
  `hark show` lists both. When you write a message in your editor, the hooks offer the items
  you're working on.
- **Refuse what would break the plan**: a commit that adds errors, a trailer that names an item that can't be
  finished, or a push of two items with one id.

Everything install writes is inside `.git/`, never in the repository's files: the hooks themselves (yours are kept,
with hark's part marked so it can be taken out; `core.hooksPath` is honoured, but never one the repository tracks),
`merge.hark` in `.git/config`, and which files it merges in `.git/info/attributes`. Run `hark hooks install` again
after upgrading hark, since new versions can add hooks.

### Merging without the hooks

A merge made where the hooks don't run, such as GitHub's merge button or a clone without them, can leave two items
with one id on main, or a reference that now leads to another item than the one it meant. hark repairs what it's
asked to: `hark check` finds both, `hark renumber` gives one of two items with one id a new one and updates every
link to it, and `check` then says what's left that needs a person. Squash and rebase merges leave no merge commit to
tell which side meant what, so for them the check before merging is all there is.

### On CI

Run `hark check` on the result of merging each pull request, and on main after each merge:

- **The result of the merge, not the branch.** Two branches can each pass and not fit together. A `pull_request`
  workflow on GitHub checks out that result by default.
- **All of the history** (`fetch-depth: 0`): `check` looks at recent merges to see whether a reference now means another
  item than its author meant, and that needs both sides.
- **Up to date before merging.** Require branches to be up to date, or use a merge queue, so that what's checked is
  what lands.

```yaml
# .github/workflows/plan.yml
name: plan
on:
  pull_request:
  merge_group:
  push:
    branches: [main]
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
        with:
          fetch-depth: 0
      - run: pipx install hark-tasks
      - run: hark check
```

`hark check --new` fails only for errors a branch adds, for a plan that has some already, and `--format json` gives
them to a script.

## With coding agents

With the skill installed, ask in plain words: *"what should I work on next?"*, *"break T00007 into pieces"*, *"we
decided on app storage for T00009"*. The agent runs `hark next` and reads the milestone's reasoning before it
recommends anything. It records a decision only once you've made it, and it adds a requirement only when work truly
can't be finished without another piece. Any agent that can run shell commands can use `hark` the same way.
[skills/hark/SKILL.md](skills/hark/SKILL.md) is what the agent reads.

Several agents, terminals, and the TUI can change one plan at once. Each change waits its turn, behind a lock the
operating system keeps, and starts from what the last one left; it's made whole or not at all. A text editor or `sed`
doesn't wait for that lock, so while others are changing the plan, change it with `hark` only.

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

## Settings

`hark config` shows every setting, its value, and where it came from. The project's are in `.plan/config.yml`, and
yours in `~/.hark.yml`: who you are when git's email doesn't say, your keys, the TUI's opening tab, and
what `e` edits a body with. Times are kept in UTC and shown in your time zone; how many hours make a day and days a
week is the project's.

**Your editor.** `tui.editor` says what `e` opens: `default` is the editor built in, `vim` is the same one with vim's
keys, and `external` goes straight to `$VISUAL` or `$EDITOR` with the whole file, as `E` always does.

**Vim's keys.** With `tui.editor: vim`, the body editor opens in normal mode, and hark's own keys step aside but for
two: ctrl+s saves, and tab completes a mention or an emoji.

| | |
| --- | --- |
| Move | `h j k l`, `w b e ge`, `W B E`, `0 ^ $`, `gg G`, `{ }`, `f F t T ; ,`, `gj gk`, ctrl+d, ctrl+u, and counts |
| Search | `/ ? n N * #`, for plain text and not a pattern |
| Change | `d c y > <` with any motion or text object, `x X s S D C Y J p P r`, `.`, `u`, and ctrl+r |
| Text objects | `i` or `a` with `w`, `W`, `p`, a bracket, or a quote |
| Insert and choose | `i a I A o O`, `v`, and `V` |
| Lines | `:12`, `:s/old/new/g`, `:%s`, and `:2,5s`: plain text too |
| Save and leave | `:w`, `:q`, `:q!`, `:wq`, `:x`, `ZZ`, and `ZQ` |

Escape never closes the editor, and `:q` refuses while there are changes that aren't saved. What you copy can be pasted
in another item. A command that isn't here, such as ctrl+v, a macro, a mark, or a named register, says so at the bottom
of the screen and does nothing: `E` opens the file in your own editor for those.

**Groups of labels.** A project can say that some labels go together, and that an item has at most one of each set:

```yaml
label_groups:
  type: {labels: [bug, feature, chore], required: true}
  area: [cli, tui, core]
```

Then `check` refuses an item with two from one group, and warns of an open one with none from a required group. The
TUI's new-item form and its labels dialog (`l`) give a choice for each group, and `--where 'type:bug'` or `type:none`
finds items by them. `hark label add feature T00012` on a `bug` is refused; `hark label swap feature T00012` puts it in `bug`'s place.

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
just media           # every picture in this README (needs python3, rsvg-convert, and ffmpeg)
scripts/targets      # check that it compiles for macOS, Linux, and Windows, from any one of them
```

On macOS, the first run of each new test binary waits on a code-signing check. Add your terminal under System
Settings → Privacy & Security → Developer Tools, and keep Spotlight out of `target/`, for a much faster suite.

## License

hark is released under the [Functional Source License, Version 1.1, MIT Future License](LICENSE.md) (FSL-1.1-MIT).
You may use, change, and share it for any purpose, at work included, except to offer a product or service that
competes with hark. Two years after each version is released, that version becomes available under the MIT license.
The libraries it's built from have licenses of their own, in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md).
