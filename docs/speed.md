# How fast hark is, and how that's known

A claim that a program got faster is easy to make and hard to believe. So each one here says what was slow, what was
changed, what that costs, and how to measure it again yourself. Every time below was measured, for both versions, on the
same machine: none is an estimate.

## Beside many other files, in 0.8

`hark review` shows what a branch changes in the plan. In a repository with 100,000 files beside the plan, 0.7.0 took 17
seconds over it, and 5 seconds over each commit with a `Fixes:` line.

Made up: a plan of 1,000 items, 100,000 small files under `src/`, and a branch that gives a fifth of the items another
estimate (`beside-100000`). On an Apple M5 Pro with 15 cores, macOS, and git 2.54.0:

| | 0.7.0, first | then | 0.8, first | then | prints the same |
| --- | ---: | ---: | ---: | ---: | --- |
| `hark review` | 17.03 s | 16.63 s | 0.30 s | 0.23 s | yes |
| `hark check --new` | 4.95 s | 4.95 s | 0.16 s | 0.12 s | yes |
| `git commit`, with `Fixes: T00015` in its message | 5.42 s | 5.18 s | 0.59 s | 0.39 s | yes |

- **What was slow** was one question to git: `git diff <commit> -- .plan`, for the plan's files that differ from a
  commit. With that many files elsewhere it takes 5 seconds, though it's asked about `.plan` alone. `check --new` and a
  commit's hooks asked it once, and `review` more often.
- **What was changed** is how that's asked. `git diff --cached <commit> -- .plan` tells what's staged and `git diff --
  .plan` what isn't, in 0.01 s each. Together they name every file that the one did. `review` also reads each end of the
  branch once now, not twice.
- **What it costs** is that second question, which can't be seen in the times: beside only 10 files (`beside-10`),
  `review` went from 0.32 s to 0.23 s, `check --new` from 0.16 s to 0.12 s, and the commit took 0.21 s in both.

Smaller, and for every plan: hark asked git again and again for the directory that it keeps its own files in, and now
asks once. On a made-up plan of 1,000 items (`plan-1000`), `hark next` takes 26 ms where it took 41, `hark check` 49 ms
where it took 67, and what they print is the same. Changing an item and committing take as long as they did.

## Reading history, in 0.6.1

`hark show` lists the commits that name an item. `hark check` says which finished items had their commits reverted. On a
history of over a million commits, 0.6.0 took 21 seconds over the first and 4 minutes over the second, every time.

Linux's history to v6.18, made to use hark: 1,398,769 commits and 80,236 items. On an Apple M5 Pro with 15 cores, macOS,
and git 2.54.0:

| | 0.6.0, first | then | 0.6.1, first | then | prints the same |
| --- | ---: | ---: | ---: | ---: | --- |
| `hark next` | 1.15 s | 0.20 s | 1.12 s | 0.19 s | yes |
| `hark show T09CB7` | 104.60 s | 21.49 s | 36.41 s | 0.20 s | yes |
| `hark show T1396C` | 99.35 s | 21.38 s | 34.15 s | 0.20 s | yes |
| `hark check` | 324.42 s | 243.98 s | 43.62 s | 0.80 s | yes |
| `hark since 2025-12-25 --summary` | 82.24 s | 3.66 s | 26.89 s | 3.68 s | yes |
| kept in `.git/hark` | 12.7 MB | | 18.8 MB | | |

VS Code's, to 1.107.0, on the same machine: 142,155 commits and 27,026 items.

| | 0.6.0, first | then | 0.6.1, first | then | prints the same |
| --- | ---: | ---: | ---: | ---: | --- |
| `hark next` | 0.38 s | 0.15 s | 0.41 s | 0.17 s | yes |
| `hark show T034CA` | 2.89 s | 0.78 s | 3.15 s | 0.13 s | yes |
| `hark show T06992` | 2.72 s | 0.78 s | 2.89 s | 0.13 s | yes |
| `hark check` | 6.92 s | 4.86 s | 3.66 s | 0.30 s | yes |
| `hark since 2025-12-26 --summary` | 1.13 s | 0.89 s | 1.06 s | 0.88 s | yes |
| kept in `.git/hark` | 4.0 MB | | 5.5 MB | | |

*First* is with nothing kept from before, as in a new clone. *Then* is the middle one of five more runs, or of one where
the first took over a minute.

### Why it was slow

It wasn't one slow thing, but the same work done again and again:

- **All of history was searched for each item.** To find the commits that name `T00012`, git was asked to look for it in
  every message there is. `check` did that again for each finished item whose commit had been reverted.
- **All of history was gone through to find the last 90 days.** A commit can be dated before the ones that it comes
  from, if a clock was wrong or it was rebased, so git can't stop at the first old one. `check` did that twice.
- **git was started for each commit and each item**, where one question could have covered them all.
- **Each merge was compared with every one of its parents**, to find the names that items' files have had.

### What was changed

- **Each message is read once.** Which items each commit names is kept in the clone, in `.git/hark/named.txt`. After
  that, only new commits are read. If commits are gone, as after a rebase, theirs are left out. A clone that gets more
  of its history, as with `git fetch --unshallow`, starts over.
- **What's known to be old is left out.** hark finds a commit with nothing recent before it, by going through all of
  them once, and remembers it, in `lately.txt`. What a commit comes from never changes, so what's before that one need
  never be looked at again. A wrong clock makes that slower, and never wrong: with a late commit far back, hark goes
  through it all, as it did.
- **One question for all of the items.**
- **Each merge is compared with its first parent only.** What it adds against that is either new, or came from another
  parent, whose own commits are read anyway. So the names found are the same.

### What it costs

- **The first run in a clone still reads everything**, and that's most of the time it takes. It's not what the second
  column shows, so look at the first.
- **Space**, in the last row of each table: a line for each commit that names an item.

### Whether it finds the same

A quick answer is no use if it's another. The last column says whether both versions printed the same, letter for
letter. The tests compare what's kept with what git finds by searching, while history is added to, merged, amended,
rebased, and thrown away; and what's found of the last days, with clocks that are weeks wrong.

### What these figures don't show

- **Neither project uses hark.** Their histories were converted: [`scripts/speed/convert`](../scripts/speed/convert)
  gives each commit that a later one says it fixes a task, and makes that line name the task. The commits, merges, and
  authors are the projects' own, but the days are moved so that the last is today's. A plan kept by people would be of
  another shape.
- **They're large.** What's saved grows with the history. On the plan [below](#a-plan-of-30000-items), with one commit,
  nothing got faster, and `check` takes 0.01 s longer. `next` is no faster on any of them, nor is `since` after its
  first run.
- **It's one machine**, with a quick disk, and nothing else running. Compare the columns rather than count on the
  seconds.

## Why dates moved, in 0.6.1

`hark forecast --since`, and a report with `--since`, try each change by itself to see what it did to a date. 0.6.0 made
a copy of the whole plan for each change first, and kept them all until the end. Now each thread goes through some of
the changes on one copy of its own.

On a made-up plan of 10,000 items, 2,000 of which were given another estimate since (`moved-10000`), on the same
machine:

| | 0.6.0 | 0.6.1 | prints the same |
| --- | ---: | ---: | --- |
| most memory | 1,405 MB | 347 MB | yes |
| time, the middle of five runs | 6.68 s | 6.08 s | |

It's the memory that this is about: it takes about as long as it did. With more cores there are more copies, so more
memory.

## What 0.6.1 made slower

On a plan of 100 items (`plan-100`), whichever version is measured first:

| | 0.6.0 | 0.6.1 |
| --- | ---: | ---: |
| `hark estimate 2h T00064`, or any command that changes the plan | 7.3 ms | 13.0 ms |
| `hark check` | 51 ms | 61 ms |
| `git commit`, with the hooks | 41 ms | 51 ms |
| the same, with `Refs: T00064` in its message | 0.12 s | 0.14 s |

- **To change the plan**, hark now has the disk confirm that a change is over before it says so. Without that, if the
  power went just then, the next command could have undone it.
- **`check`** asks git two more questions: whether all of the plan is checked out, and where the clone keeps what hark
  knows of its history.
- **A commit's hooks** note what it's made on, so that of commits made at once in one folder, each gets its own changes.
  In 0.6.0 about half of those lost them.

## A plan of 30,000 items

Made up, and all in one commit, on the same machine:

| | 0.6.0, first | then | 0.6.1, first | then | prints the same |
| --- | ---: | ---: | ---: | ---: | --- |
| `hark next` | 0.49 s | 0.21 s | 0.49 s | 0.21 s | yes |
| `hark show T03A99` | 0.33 s | 0.10 s | 0.33 s | 0.10 s | yes |
| `hark show T07530` | 0.32 s | 0.10 s | 0.32 s | 0.10 s | yes |
| `hark check` | 0.31 s | 0.10 s | 0.32 s | 0.11 s | yes |
| `hark since 2025-12-26 --summary` | 0.77 s | 0.55 s | 0.74 s | 0.52 s | yes |
| kept in `.git/hark` | 4.9 MB | | 4.9 MB | | |

This is the time to read the plan itself, with next to no history. The first run makes the store that later ones read.

## Measure it yourself

It takes git, Python 3.9 or later, and each version of hark to compare. For Linux it downloads about 2 GB.

```sh
cargo install --locked --root old hark-tasks@0.6.0    # or @0.7.0, for what 0.8 made faster
cargo build --release
scripts/speed/measure linux old/bin/hark target/release/hark
scripts/speed/measure vscode old/bin/hark target/release/hark
scripts/speed/measure plan-30000 old/bin/hark target/release/hark
scripts/speed/measure moved-10000 old/bin/hark target/release/hark
scripts/speed/measure plan-100 old/bin/hark target/release/hark
scripts/speed/measure beside-100000 old/bin/hark target/release/hark
```

Each prints a table like those above, with a few rows more, and the machine it ran on. All that each version printed is
left beside it, with the differences, if there are any. Given the path to a repository of your own, it measures that, on
a copy.
