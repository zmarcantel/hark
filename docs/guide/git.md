# Git

hark works with git in four places: hooks in your clone, trailers in commit messages, merges, and CI. It needs git 2.37
(June 2022) or later. With an older git, `hark hooks install` says so, and so does any command that git couldn't answer;
`hark check` fails, as it can't look at recent merges. A newer one adds little: from 2.40 on, a `post-rewrite` hook of
your own is told when hark makes a commit again, and from 2.44 on, a conflict in an item has your branches' names.

## The hooks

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
- **Merge `people.yml` and `teams.yml` by person and team.** Two branches that each add someone, or that change
  different things about one team, don't conflict.
- **Act on commit messages.** `Fixes: T00012` marks the item done, in the same commit. See [Trailers](#trailers). When
  you write a message in your editor, the hooks offer the items you're working on.
- **Refuse what would break the plan**: a commit that adds errors, a trailer that names an item that can't be
  finished, or a push of two items with one id or of a plan that can't be read.
- **Say when a merge or a rebase breaks the plan.** One branch finishes an item while another has it wait for open work:
  each is fine alone, and git joins them without asking. The hooks say what's wrong, and it can't be pushed until it's
  right.
- **Say when two people started one item.** Neither could see the other's start before it was pushed, and git joins the
  two without a word. After the merge or rebase that brings them together, the hooks say `T00012 was started by both
  @ana and @ben`. Nothing is refused: it's for the two of them to settle.

Everything install writes is inside `.git/`, never in the repository's files: the hooks themselves (yours are kept,
with hark's part marked so it can be taken out; `core.hooksPath` is honoured, but never one the repository tracks),
`merge.hark` in `.git/config`, and which files it merges in `.git/info/attributes`. Run `hark hooks install` again
after upgrading hark, since new versions can add hooks, or change what they do. `hark check` warns when this clone's
aren't the ones your version would install, and so do the hooks when a trailer changes the plan. In a clone without any,
nothing is said.

To put the plan's change in the commit you just made, hark makes that commit again. Your message, the author, and the
dates stay as they were. Your own hooks run once: your `post-commit` runs after hark's part, so it sees the commit that
stays. If you amend a commit and take `Fixes:` out, your `post-commit` and `post-rewrite` run again, since by then they
have seen the one that's gone. A signed commit is signed again, and one that isn't stays so. If you signed with an SSH
key other than your usual one, it's signed with the usual one, and hark says so.

Several people or agents can commit at once in the same folder. Each commit gets the changes that its own trailers ask
for, and no others. If someone's commit lands on top of yours before yours is done, hark makes theirs again too, with
nothing in it changed, so its hash is another. Git itself makes only one commit at a time: whoever is told that
`index.lock` exists has to try again.

A plan has to be in git for any of this. Some repositories have git ignore every file that starts with a dot, as Linux's
does, and `.plan/` with them. `hark init` and `hark check` say so, and how to put it right.

If your own git settings have every repository on the machine use one folder of hooks (`core.hooksPath` with `--global`),
hark leaves that folder alone and says how to give this clone hooks of its own: each repository would run hark's part,
and taking it out of one would take it out of all.

## Trailers

A trailer is a line at the end of a commit's message that names items:

```
Retry downloads with a delay that grows

Fixes: T00012
```

| Trailer | What it does |
| --- | --- |
| `Fixes:` or `Closes:` | Marks the item done, in the same commit |
| `Starts:` | Marks it in progress, and assigns it to the commit's author if nobody has it |
| `Hands-off:` | [Hands it to someone](people.md#handing-work-off), who comes after the item: `Hands-off: T00012 uma` |
| `Verified:` | Marks it done too, but says that earlier commits did the work, and it has now been seen to hold: a CI run passed, say. `Verified: T00009 79c137a` names the commit that was checked, and `hark show` lists both |
| `Refs:` or `See:` | Only mentions it, so that `hark show` lists the commit |

A short id with its letters will do: `Fixes: t12` is written into the message as `Fixes: T00012`. A number alone won't,
as it could be anything.

Git takes lines for trailers only in the last paragraph of a message, after the first line, and only if it's made up of
them. An empty line before a `Co-authored-by:` that comes after it is enough to lose one. The hooks say so if a
`Fixes: T00012` is on a line anywhere else, where it does nothing, and so does the check [in CI](#on-ci). Issues of
another tracker, such as `#412` or `acme/pod#412`, may stand beside the ids, and are passed over. So is a line that
names only a commit, as Linux's do: `Fixes: 1a2b3c4d5e6f ("mm: count pages")`. No item is looked for in it, and the
commit still counts as any other does. An item beside a commit is refused, except in `Verified:`.

A trailer in a merge's own message acts as in any other commit. What's in it can't stop the merge, though: if an item
can't be finished, say, the merge is kept, and hark says why and what to run. A merge that came to you as it is, by a
pull that only moved your branch forward, is left as it was made.

In a sparse checkout, a trailer that changes the plan needs all of `.plan` checked out, since an item may wait for one
that isn't there. Without it, the commit is refused, and `git sparse-checkout add .plan` puts that right. The rest can
stay out, and a commit with no such trailer isn't held up. A shallow clone has every file, and works as any other.

`trailers` in the [settings](settings.md) says what each does, and can add your own.

## Branches

Main is the plan, and a branch is a proposal until it's merged. An item that's in progress on a branch is still todo on
main, so hark reads the branches in your clone too, and says of it `started on ana/T00012-retry`. It's then not ready
for anyone else to start: `hark next` has it with what's in progress, `is:ready` leaves it out, and `ready` is `false`
in JSON, with the branches in `started_on`, and in `started_by` who has it there.

Once main sets an item back to `todo`, a branch whose last commit is older no longer counts as having started it, as one
that was squashed and never deleted. A new commit there makes it count again.

The same goes for main as others have it, if you've fetched it and not merged it yet: what it has started or finished
since you parted isn't there to be started here. `hark next` says how far ahead it is, and the terminal UI does in its
top line, as `main: 3 ahead, 2 items`.

Main is whatever your project calls it: `branches.main` in the [settings](settings.md), or else the default branch of
`origin`, or else a local `main`, `master`, or `trunk`. As others have it, it's the branch that yours follows, such as
`origin/main` or `upstream/develop`. hark calls it by its own name in what it prints.

If the newest branch for an item hands it to someone, main says that too: `started on ana/T00012-retry, handed to uma`.
Uma has it in `hark next` before anything is merged, which is when a review is.

A branch has started an item if:

- **its own commits set the item's status,** and left it in progress, handed off, or done. One that set it back to todo,
  or dropped it, hasn't, whatever else says so;
- or, if they didn't touch the status, the branch is **named** for the item, as `hark branch` names one, or **linked**
  to it with `hark branch link`, or a commit on it has a **trailer** such as `Starts:`. `Refs:` only mentions an item.

### Whose branches count

Anyone can write in a commit that they've started every item, under any name and email. So hark goes by where a branch
came from. It holds up an item only if what it says of the item:

- **is on a branch of the project's own remote,** where pushing takes permission. That's `origin`, and the remote that
  your main follows if it's another, as in a clone of your fork;
- **or was committed in this clone,** in any of its worktrees, by git's own log of what was done here. It's still yours
  after a rebase;
- **or is a link you made,** with `hark branch link`.

Anything else is a hint, such as a pull request from a fork that you fetched to try. The item is still ready, and hark
says `maybe started on pr-12` beside it, once however many there are, with the branches in `maybe_started_on` in JSON.
To accept what it says, assign the item on main.

That's also what becomes of a colleague's work that you fetched from their own fork, and of your own if git's log no
longer has it: git keeps 90 days unless told otherwise, and some other programs commit without writing any.

A stranger's branch may have changed the settings too. If you have one checked out, its `branches.main` counts only if
it's a branch of `origin`, you set it yourself, or `origin`'s default branch says the same.

### What you can see of others' work

hark knows what your clone has. It reserves nothing between machines, and never asks a server who has what. So say Ana
starts T00012. What hark tells Ben depends on how far that has come:

| Ana's start is | Ben's hark |
| --- | --- |
| only in her clone, committed or not | knows nothing of it: `next` offers him T00012, and he can start it |
| pushed, to a branch or to main | still knows nothing |
| fetched by Ben | says where, as `started on origin/main by ana`, passes over it in `next --take`, and refuses to start it without `--force` |
| in the main that he has checked out | has it as in progress, with `@ana`, and refuses the same |

If Ben starts it too in the first two, they find out when their work meets: git joins the two starts, and [the
hooks](#the-hooks) say `T00012 was started by both @ana and @ben`.

**Who does what is agreed by talking,** in whatever way your team does. hark keeps the record of it, and points out
where two records don't agree. It can't stop two people from beginning the same thing, and doesn't promise to.

**To take work from several machines,** as when each runs an agent, have each fetch first, and push what it took at
once, before the work:

```sh
git pull --rebase
hark next --take
git commit -m "Take it" .plan && git push
```

That leaves only the moments in between. Two that take the same item in them both see it at the second one's next pull,
which the refused push asks for. Within one clone, `next --take` gives an item out [only once](people.md#taking-work).

### What else to know

In the terminal UI, `b` makes a branch for the selected item and goes to it, or goes to the one it has, as
`hark branch T00012` does: it says which branch first, and asks. What you've typed and not saved stays, but undo doesn't
reach back to before it.

Only a branch's own commits count: those that main doesn't have. `hark branch` lists the branches, and what each is
for.

hark never fetches, so it knows a remote's branches as of your last `git fetch`, and only those with a commit in the
last 90 days (`branches.window_days`). In a shallow or partial clone, a status that can't be read without fetching is
left out, and names, links, and trailers say the rest. Every remote's main is left out, and so are the branches of
GitHub's merge queue.

hark keeps what it read, and reads a branch again only when it moves or main takes in some of it. The first time, with
thousands of them, it reads the newest 5,000, says how many are left, and goes on with those the next time.

So what others have to see goes on main: a new date, or that you've taken an item, if two people starting it would cost
much.

### Questions asked on a branch

A decision that someone writes on a branch isn't in main's plan until it's merged, and they may be waiting for the answer
until then. So `hark next`, `hark standup`, and the terminal UI's decisions list the open ones under a heading of their
own:

```text
Asked on branches only (2), as of the last fetch, 2027-02-01, without 3 branches that weren't read
    T00031  Which database?  @ben  on origin/ben/T00030-store
    T00031  Which cache?  on ana/T00029-cache
```

Main's own counts leave them out, and there may be more, on branches that weren't pushed, fetched, or read. Here each can
only be read: answer it on its branch, or bring it to main. Two may have the same id, as above, until both are merged and
[the hooks](#the-hooks) give one of them another. `hark show T00031` says which branches have it. With `--where`,
`--label`, or `--team` they're left out, as what isn't in the plan here can't be matched.

## Merging without the hooks

A merge made where the hooks don't run, such as GitHub's merge button or a clone without them, can leave two items
with one id on main, or a reference that now leads to another item than the one it meant. hark repairs what it's
asked to: `hark check` finds both, `hark renumber` gives one of two items with one id a new one and updates every
link to it, and `check` then says what's left that needs a person. Squash and rebase merges leave no merge commit to
tell which side meant what, so for them the check before merging is all there is.

## On CI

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
      - run: hark check --commits "$FROM"
        env:
          FROM: ${{ github.event.pull_request.base.sha || github.event.merge_group.base_sha || github.event.before }}
```

`--commits` is for the trailers. A `Fixes: T00012` acts through the git hooks, so in a commit made where they don't run,
as in a clone without them or by GitHub's merge button, it does nothing, and the item stays open. With `--commits FROM`,
the check reads the commits since that one, and fails if a trailer in them asked for a change that was never made. It
names the item, the commit, and the command that makes the change. A commit that's reverted, or an item that was
reopened since, is no error. Only those commits are read, so it's as quick on a long history as on
a short one.

`hark check --new` fails only for errors a branch adds, for a plan that has some already, and checks the trailers of the
branch's own commits. `--format json` gives them to a script.
